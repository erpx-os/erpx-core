//! Owner-owned caller-unit read plans for Support. Generated from the retired
//! TypeScript SELECT literals with the exact positional payloads; the mounted
//! `support/command-plan` route resolves the allow-listed kind here and returns
//! the statement for the caller to prepare and execute on its own open unit.
//!
//! This family covers small owner-local Support read sets: service-team
//! coverage/history/name on `service_teams`, `service_team_coverage` and
//! `service_team_revisions`, ticket-portal response/acknowledgement reads on
//! `support_ticket_portal_responses` and `support_ticket_portal_acknowledgements`,
//! ticket/incident event history on `support_ticket_events` and
//! `support_incident_events`, incident-ticket link reads on
//! `support_incident_tickets`, `support_tickets` and `support_incidents`, and
//! ticket source-image snapshots on `support_tickets` used by the private-file
//! and portal-preview consistency witnesses. It also plans the owner-local
//! attachment-migration scope read on `support_tickets` consumed by Files and
//! the service-team option reads on `service_teams`, `service_team_revisions`,
//! `service_team_members` and `service_team_coverage`. It also plans the
//! incident-detail ticket candidate read on `support_tickets` and
//! `support_incident_tickets`, the SLA workspace active-ticket read on
//! `support_tickets` and the SLA policy point/approved reads on
//! `support_sla_policies`. It finally plans the package-obligation/Portal read
//! family: the Portal table fence probe, the both-table portal installed probe,
//! the binding/response/identity/ack aggregate and the Company-wide
//! ticket/incident/session/SLA obligation facts.
//! It also plans the Support Calendar family: the scoped open-ticket and
//! open-incident calendar feeds on `support_tickets` and `support_incidents`,
//! carrying the owner-name/team projection and the actor-scoped read predicate
//! as fixed native SQL with only scalar values crossing the wire. The
//! incident-attachment witness reads run directly on the leased connection.
//! It plans the Sales projection family:
//! support-case counts, open cases and CRM source cases, where order scope,
//! ticket-actor policy and source-id-set predicates stay fixed native SQL and
//! variable id lists cross only as scalar JSON binds. It also plans the SLA
//! alert workspace read and the ticket-recipient read, where the actor id or
//! ticket id leads the owner-scope binds and the eligibility/reviewer-count
//! predicates stay fixed native SQL over the closed Identity/People projections.
//! It finally plans the Support-detail customer-contact-notes read over the
//! closed Sales column projection, scoped by order id and company id.
//! It also plans the executive Support evidence searches and by-id reads on
//! `support_tickets`/`support_incidents` (optional query/cursor values are
//! NULL-safe positional binds), the evidence eligibility witness, the complete
//! ticket-portal image reads (the binding-id list is one JSON scalar bind).
//! Caller-unit watches and locks live in their own `NativeSupportGuard` and
//! `NativeSupportLockStatement` registries.
//! Reads carry no receipt/audit/outbox ledger: the caller executes them on the
//! same unit as the surrounding command. No SQL is ever accepted from the wire
//! and no TypeScript SQL remains for these kinds.

use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId, UserId};
use sqlx::{Connection, PgConnection, Row};

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound and `bind_count` the number
/// of positional arguments the caller must send.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeSupportReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Native successor of the TypeScript `serviceCoverageSettingsHistory` read.
/// The caller binds `[company_id]`.
pub const RD_SERVICE_COVERAGE_HISTORY: &str = "support_rd_service_coverage_history";
const SQL_SERVICE_COVERAGE_HISTORY: &str =
    "SELECT t.name title,r.version,r.actor_id actor,r.created_at at,'Service coverage' kind FROM service_team_revisions r JOIN service_teams t ON t.id=r.team_id AND t.company_id=r.company_id WHERE r.company_id=? ORDER BY r.created_at DESC";
const READ_SERVICE_COVERAGE_HISTORY: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_COVERAGE_HISTORY,
    sql: SQL_SERVICE_COVERAGE_HISTORY,
    bind_count: 1,
};

/// Native successor of the TypeScript `resolveServiceTeam` coverage read.
/// The caller binds `[company_id, category, company_id, branch_id, department_id]`.
pub const RD_SERVICE_TEAM_COVERAGE: &str = "support_rd_service_team_coverage";
const SQL_SERVICE_TEAM_COVERAGE: &str = "SELECT t.*,c.scope_kind,c.scope_node_id FROM service_team_coverage c JOIN service_teams t ON t.id=c.team_id AND t.company_id=c.company_id WHERE c.company_id=? AND c.category=? AND t.active=1 AND ((c.scope_kind='holding' AND c.scope_node_id=?) OR (c.scope_kind='branch' AND c.scope_node_id=?) OR (c.scope_kind='department' AND c.scope_node_id=?)) ORDER BY CASE c.scope_kind WHEN 'department' THEN 3 WHEN 'branch' THEN 2 ELSE 1 END DESC,t.id";
const READ_SERVICE_TEAM_COVERAGE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_COVERAGE,
    sql: SQL_SERVICE_TEAM_COVERAGE,
    bind_count: 5,
};

/// Native successor of the TypeScript service-team name lookups used by the
/// records employee-request and workflow flow-routing facts. The caller binds
/// `[team_id, company_id]` and receives the single team name row.
pub const RD_SERVICE_TEAM_NAME: &str = "support_rd_service_team_name";
const SQL_SERVICE_TEAM_NAME: &str =
    "SELECT name FROM service_teams WHERE id=? AND company_id=?";
const READ_SERVICE_TEAM_NAME: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_NAME,
    sql: SQL_SERVICE_TEAM_NAME,
    bind_count: 2,
};

/// Native successor of the TypeScript `ticketPortalResponse` read. The caller
/// binds `[binding_id]` and receives the latest published response row.
pub const RD_TICKET_PORTAL_RESPONSE: &str = "support_rd_ticket_portal_response";
const SQL_TICKET_PORTAL_RESPONSE: &str =
    "SELECT id,response_version,message,created_at FROM support_ticket_portal_responses WHERE binding_id=? ORDER BY response_version DESC LIMIT 1";
const READ_TICKET_PORTAL_RESPONSE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_RESPONSE,
    sql: SQL_TICKET_PORTAL_RESPONSE,
    bind_count: 1,
};

/// Native successor of the TypeScript `ticketPortalAcknowledgedAt` read. The
/// caller binds `[binding_id, response_id]` and receives the acknowledgement
/// timestamp row.
pub const RD_TICKET_PORTAL_ACKNOWLEDGED_AT: &str = "support_rd_ticket_portal_acknowledged_at";
const SQL_TICKET_PORTAL_ACKNOWLEDGED_AT: &str =
    "SELECT created_at FROM support_ticket_portal_acknowledgements WHERE binding_id=? AND response_id=?";
const READ_TICKET_PORTAL_ACKNOWLEDGED_AT: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_ACKNOWLEDGED_AT,
    sql: SQL_TICKET_PORTAL_ACKNOWLEDGED_AT,
    bind_count: 2,
};

/// Native successor of the TypeScript portal decision replay proof at
/// `ticket-portal.ts:decisionReplayProof`. The caller binds
/// `[command_id, binding_id, company_id, actor_id, action, result_json]` and
/// receives one row only when the stored receipt matches its immutable event.
/// The retired literal is carried verbatim; no lock, advisory or write is added.
pub const RD_TICKET_PORTAL_DECISION_REPLAY: &str = "support_rd_ticket_portal_decision_replay";
const SQL_TICKET_PORTAL_DECISION_REPLAY: &str =
    "SELECT 1 FROM support_ticket_portal_events event JOIN command_receipts receipt ON receipt.command_id=event.command_id AND receipt.record_id=event.binding_id AND receipt.actor_id=event.actor_id AND receipt.operation='support.ticket-portal.'||event.action AND receipt.authority_json::jsonb->>'companyId'=event.company_id WHERE event.command_id=? AND event.binding_id=? AND event.company_id=? AND event.actor_id=? AND event.action=? AND receipt.result_json::jsonb=?::jsonb AND receipt.result_json::jsonb=jsonb_build_object('id',event.binding_id,'status',CASE event.action WHEN 'prepare' THEN 'draft' WHEN 'approve' THEN 'approved' WHEN 'reject' THEN 'rejected' ELSE 'revoked' END,'version',event.version)";
const READ_TICKET_PORTAL_DECISION_REPLAY: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_DECISION_REPLAY,
    sql: SQL_TICKET_PORTAL_DECISION_REPLAY,
    bind_count: 6,
};

/// Native successor of the TypeScript portal response replay proof at
/// `ticket-portal.ts:responseReplayProof`. The caller binds
/// `[command_id, binding_id, company_id, actor_id, result_json]` and receives
/// one row only when the stored receipt matches its immutable response.
/// The retired literal is carried verbatim; no lock, advisory or write is added.
pub const RD_TICKET_PORTAL_RESPONSE_REPLAY: &str = "support_rd_ticket_portal_response_replay";
const SQL_TICKET_PORTAL_RESPONSE_REPLAY: &str =
    "SELECT 1 FROM support_ticket_portal_responses response JOIN command_receipts receipt ON receipt.command_id=response.command_id AND receipt.record_id=response.binding_id AND receipt.actor_id=response.actor_id AND receipt.operation='support.ticket-portal.respond' AND receipt.authority_json::jsonb->>'companyId'=response.company_id WHERE response.command_id=? AND response.binding_id=? AND response.company_id=? AND response.actor_id=? AND receipt.result_json::jsonb=?::jsonb AND receipt.result_json::jsonb=jsonb_build_object('id',response.id,'bindingId',response.binding_id,'version',response.response_version,'status','published','message',response.message,'publishedAt',response.created_at)";
const READ_TICKET_PORTAL_RESPONSE_REPLAY: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_RESPONSE_REPLAY,
    sql: SQL_TICKET_PORTAL_RESPONSE_REPLAY,
    bind_count: 5,
};

/// Native successor of the TypeScript `supportTicketPortalTicketImage` read.
/// The caller binds `[ticket_id]` and receives the owner's ticket row snapshot
/// used by the portal change-witness. The retired literal is carried verbatim:
/// no Company scope, lock, advisory or assertion is added to this read.
pub const RD_TICKET_PORTAL_TICKET_IMAGE: &str = "support_rd_ticket_portal_ticket_image";
const SQL_TICKET_PORTAL_TICKET_IMAGE: &str =
    "SELECT to_jsonb(ticket)::text image FROM support_tickets ticket WHERE ticket.id=?";
const READ_TICKET_PORTAL_TICKET_IMAGE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_TICKET_IMAGE,
    sql: SQL_TICKET_PORTAL_TICKET_IMAGE,
    bind_count: 1,
};

/// Native successor of the TypeScript `support_ticket_events` history read used
/// by the support detail. The caller binds `[ticket_id]` and receives the event
/// rows in descending version order.
pub const RD_TICKET_EVENT_HISTORY: &str = "support_rd_ticket_event_history";
const SQL_TICKET_EVENT_HISTORY: &str =
    "SELECT * FROM support_ticket_events WHERE ticket_id=? ORDER BY version DESC";
const READ_TICKET_EVENT_HISTORY: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_EVENT_HISTORY,
    sql: SQL_TICKET_EVENT_HISTORY,
    bind_count: 1,
};

/// Native successor of the TypeScript `support_incident_events` history read
/// used by the incident detail. The caller binds `[incident_id]` and receives
/// the event rows in descending version order.
pub const RD_INCIDENT_EVENT_HISTORY: &str = "support_rd_incident_event_history";
const SQL_INCIDENT_EVENT_HISTORY: &str =
    "SELECT * FROM support_incident_events WHERE incident_id=? ORDER BY version DESC";
const READ_INCIDENT_EVENT_HISTORY: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_INCIDENT_EVENT_HISTORY,
    sql: SQL_INCIDENT_EVENT_HISTORY,
    bind_count: 1,
};

/// Native successor of the TypeScript ticket-detail incident link read. The
/// caller binds `[ticket_id]` and receives the active incidents linked to that
/// ticket, newest first.
pub const RD_TICKET_INCIDENT_LINKS: &str = "support_rd_ticket_incident_links";
const SQL_TICKET_INCIDENT_LINKS: &str =
    "SELECT i.id,i.title,i.status FROM support_incident_tickets l JOIN support_incidents i ON i.id=l.incident_id WHERE l.ticket_id=? AND l.active ORDER BY i.updated_at DESC";
const READ_TICKET_INCIDENT_LINKS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_INCIDENT_LINKS,
    sql: SQL_TICKET_INCIDENT_LINKS,
    bind_count: 1,
};

/// Native successor of the TypeScript incident-detail ticket link read. The
/// caller binds `[incident_id]` and receives the active tickets linked to that
/// incident with their linked version.
pub const RD_INCIDENT_TICKET_LINKS: &str = "support_rd_incident_ticket_links";
const SQL_INCIDENT_TICKET_LINKS: &str =
    "SELECT t.id,t.title,t.status,t.version,l.linked_version FROM support_incident_tickets l JOIN support_tickets t ON t.id=l.ticket_id WHERE l.incident_id=? AND l.active ORDER BY l.linked_at,t.id";
const READ_INCIDENT_TICKET_LINKS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_INCIDENT_TICKET_LINKS,
    sql: SQL_INCIDENT_TICKET_LINKS,
    bind_count: 1,
};

/// Native successor of the TypeScript incident-detail ticket candidate read.
/// The caller binds `[company_id, branch_id, department_id, incident_id]` and
/// receives the linkable sales-order tickets not already linked to the incident.
pub const RD_INCIDENT_TICKET_CANDIDATES: &str = "support_rd_incident_ticket_candidates";
const SQL_INCIDENT_TICKET_CANDIDATES: &str =
    "SELECT id,title,version FROM support_tickets WHERE company_id=? AND branch_id=? AND department_id IS NOT DISTINCT FROM ?::text AND source_kind='sales_order' AND id NOT IN(SELECT ticket_id FROM support_incident_tickets WHERE incident_id=? AND active) ORDER BY updated_at DESC LIMIT 200";
const READ_INCIDENT_TICKET_CANDIDATES: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_INCIDENT_TICKET_CANDIDATES,
    sql: SQL_INCIDENT_TICKET_CANDIDATES,
    bind_count: 4,
};

/// Native successor of the TypeScript `supportSlaWorkspace` active-ticket read.
/// The caller binds `[company_id, branch_id, branch_id, department_id, department_id]`
/// and receives the scoped tickets carrying a live SLA clock.
pub const RD_SLA_WORKSPACE_TICKETS: &str = "support_rd_sla_workspace_tickets";
const SQL_SLA_WORKSPACE_TICKETS: &str =
    "SELECT id,title,status,owner_id,sla_policy_id,sla_policy_version,sla_clock_json FROM support_tickets WHERE company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) AND sla_clock_json IS NOT NULL AND status NOT IN ('closed','cancelled') ORDER BY updated_at DESC,id";
const READ_SLA_WORKSPACE_TICKETS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SLA_WORKSPACE_TICKETS,
    sql: SQL_SLA_WORKSPACE_TICKETS,
    bind_count: 5,
};

/// Native successor of the TypeScript SLA policy point read used by the policy
/// detail. The caller binds `[policy_id, company_id]` and receives the single
/// owner-local policy row.
pub const RD_SLA_POLICY_POINT: &str = "support_rd_sla_policy_point";
const SQL_SLA_POLICY_POINT: &str =
    "SELECT * FROM support_sla_policies WHERE id=? AND company_id=?";
const READ_SLA_POLICY_POINT: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SLA_POLICY_POINT,
    sql: SQL_SLA_POLICY_POINT,
    bind_count: 2,
};

/// Native successor of the TypeScript SLA policy approved-list read used by
/// the support detail. The caller binds `[company_id]` and receives the
/// owner's approved policies ordered by name.
pub const RD_SLA_POLICY_APPROVED: &str = "support_rd_sla_policy_approved";
const SQL_SLA_POLICY_APPROVED: &str =
    "SELECT id,name,version FROM support_sla_policies WHERE company_id=? AND status='approved' ORDER BY name";
const READ_SLA_POLICY_APPROVED: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SLA_POLICY_APPROVED,
    sql: SQL_SLA_POLICY_APPROVED,
    bind_count: 1,
};

/// Native successors of the TypeScript SLA policy workspace/work list reads.
/// The caller binds `[user_id, company_id]`: the user id leads the eligibility
/// flag and the company id scopes the policy rows. The policy-recipient and
/// reviewer projections are inlined verbatim from the retired owner literal;
/// no SQL is accepted from the wire and no write ledger is attached to them.
pub const RD_SLA_POLICY_WORKSPACE: &str = "support_rd_sla_policy_workspace";
const SQL_SLA_POLICY_WORKSPACE: &str =
    "SELECT p.*,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=p.company_id AND m.user_id<>p.created_by AND m.scope_kind='holding' AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=p.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=NULL::text) OR (a.scope_kind='department' AND a.scope_node_id=NULL::text)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND m.user_id=?) THEN 1 ELSE 0 END actor_eligible FROM support_sla_policies p WHERE p.company_id=? ORDER BY p.created_at DESC,p.id";
const READ_SLA_POLICY_WORKSPACE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SLA_POLICY_WORKSPACE,
    sql: SQL_SLA_POLICY_WORKSPACE,
    bind_count: 2,
};

pub const RD_SLA_POLICY_WORK: &str = "support_rd_sla_policy_work";
const SQL_SLA_POLICY_WORK: &str =
    "SELECT p.*,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=p.company_id AND m.user_id<>p.created_by AND m.scope_kind='holding' AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=p.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=NULL::text) OR (a.scope_kind='department' AND a.scope_node_id=NULL::text)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND m.user_id=?) THEN 1 ELSE 0 END actor_eligible,(SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=p.company_id AND m.user_id<>p.created_by AND m.scope_kind='holding' AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=p.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=NULL::text) OR (a.scope_kind='department' AND a.scope_node_id=NULL::text)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) reviewers FROM support_sla_policies p WHERE p.company_id=? ORDER BY p.updated_at DESC";
const READ_SLA_POLICY_WORK: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SLA_POLICY_WORK,
    sql: SQL_SLA_POLICY_WORK,
    bind_count: 2,
};

/// Native successors of the TypeScript package-obligation/Portal read family.
/// The caller binds `[]` for the Portal table fence probe, `[now, company_id]`
/// for the binding aggregate and `[company_id, company_id, company_id, now,
/// company_id, now]` for the obligation facts. Only revisions/counts leave the
/// owner; customer content and staff identities never cross this read.
pub const RD_PORTAL_BINDINGS_INSTALLED: &str = "support_rd_portal_bindings_installed";
const SQL_PORTAL_BINDINGS_INSTALLED: &str =
    "SELECT to_regclass('support_ticket_portal_bindings') IS NOT NULL installed";
const READ_PORTAL_BINDINGS_INSTALLED: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_PORTAL_BINDINGS_INSTALLED,
    sql: SQL_PORTAL_BINDINGS_INSTALLED,
    bind_count: 0,
};

/// Native successor of the TypeScript `supportTicketPortalInstalled` fence
/// probe. Both portal tables must exist; the caller binds `[]` and receives
/// the `installed` alias. The single-table `support_rd_portal_bindings_installed`
/// kind stays registered unchanged for its own callers.
pub const RD_TICKET_PORTAL_INSTALLED: &str = "support_rd_ticket_portal_installed";
const SQL_TICKET_PORTAL_INSTALLED: &str =
    "SELECT to_regclass('support_ticket_portal_bindings') IS NOT NULL AND to_regclass('support_ticket_portal_acknowledgements') IS NOT NULL installed";
const READ_TICKET_PORTAL_INSTALLED: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_INSTALLED,
    sql: SQL_TICKET_PORTAL_INSTALLED,
    bind_count: 0,
};

pub const RD_SUPPORT_PACKAGE_PORTAL_BINDINGS: &str = "support_rd_support_package_portal_bindings";
const SQL_SUPPORT_PACKAGE_PORTAL_BINDINGS: &str =
    "SELECT binding.id,to_jsonb(binding) binding,(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM support_ticket_portal_events event WHERE event.binding_id=binding.id) events,(SELECT jsonb_agg(to_jsonb(identity) ORDER BY identity.binding_id) FROM support_ticket_portal_identities identity WHERE identity.binding_id=binding.id) identities,(SELECT jsonb_agg(to_jsonb(response) ORDER BY response.id) FROM support_ticket_portal_responses response WHERE response.binding_id=binding.id) responses,(SELECT jsonb_agg(to_jsonb(ack) ORDER BY ack.id) FROM support_ticket_portal_acknowledgements ack WHERE ack.binding_id=binding.id) acknowledgements,binding.status='draft' OR binding.status='approved' AND binding.expires_at>? pending FROM support_ticket_portal_bindings binding WHERE binding.company_id=? ORDER BY binding.id";
const READ_SUPPORT_PACKAGE_PORTAL_BINDINGS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SUPPORT_PACKAGE_PORTAL_BINDINGS,
    sql: SQL_SUPPORT_PACKAGE_PORTAL_BINDINGS,
    bind_count: 2,
};

pub const RD_SUPPORT_PACKAGE_OBLIGATION_FACTS: &str = "support_rd_support_package_obligation_facts";
const SQL_SUPPORT_PACKAGE_OBLIGATION_FACTS: &str =
    "SELECT 'ticket' kind,id,version,status state FROM support_tickets WHERE company_id=? AND source_kind<>'field_service' AND status NOT IN ('closed','cancelled') UNION ALL SELECT 'incident',id,version,status FROM support_incidents WHERE company_id=? AND status NOT IN ('closed','cancelled') UNION ALL SELECT 'session',id,version,status FROM support_sessions WHERE company_id=? AND status IN ('pending','approved') AND expires_at>? UNION ALL SELECT 'sla',t.id,COALESCE(a.version,0),CASE WHEN a.id IS NULL THEN 'undrained' ELSE 'unacknowledged' END FROM support_tickets t LEFT JOIN support_sla_alerts a ON a.ticket_id=t.id WHERE t.company_id=? AND a.acknowledged_by IS NULL AND (a.id IS NOT NULL OR (t.sla_clock_json->>'breachedAt')::bigint IS NOT NULL OR t.sla_clock_json->>'state'='running' AND ((t.sla_clock_json->>'dueAt')::bigint<? OR t.status IN ('closed','cancelled'))) ORDER BY kind,id";
const READ_SUPPORT_PACKAGE_OBLIGATION_FACTS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SUPPORT_PACKAGE_OBLIGATION_FACTS,
    sql: SQL_SUPPORT_PACKAGE_OBLIGATION_FACTS,
    bind_count: 6,
};

/// Native successor of the TypeScript portal-preview ticket source image read.
/// The caller binds `[ticket_id, company_id]` and receives the owned snapshot
/// used as the before/after consistency witness.
pub const RD_TICKET_SOURCE_IMAGE: &str = "support_rd_ticket_source_image";
const SQL_TICKET_SOURCE_IMAGE: &str =
    "SELECT to_jsonb(ticket)::text image FROM support_tickets ticket WHERE ticket.id=? AND ticket.company_id=?";
const READ_TICKET_SOURCE_IMAGE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_SOURCE_IMAGE,
    sql: SQL_TICKET_SOURCE_IMAGE,
    bind_count: 2,
};

/// Native successor of the TypeScript private-file attachment ticket source
/// image read. The caller binds `[ticket_id, company_id]` and receives the
/// owned row snapshot plus the source/order/customer references needed by the
/// attachment consistency witness.
const SQL_TICKET_ATTACHMENT_SOURCE_IMAGE: &str =
    "SELECT to_jsonb(t)::text image,t.source_record_json,t.order_id,t.customer_id FROM support_tickets t WHERE t.id=$1 AND t.company_id=$2";

/// Native successor of the TypeScript `legacyAttachmentScopesupport` read.
/// The caller binds `[ticket_id]` and receives the Company/branch/department
/// scope and version used by the Files legacy attachment owner witness.
pub const RD_ATTACHMENT_MIGRATION_SCOPE: &str = "support_rd_attachment_migration_scope";
const SQL_ATTACHMENT_MIGRATION_SCOPE: &str =
    "SELECT company_id,branch_id branch_id,department_id department_id,version FROM support_tickets WHERE id=?";
const READ_ATTACHMENT_MIGRATION_SCOPE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_ATTACHMENT_MIGRATION_SCOPE,
    sql: SQL_ATTACHMENT_MIGRATION_SCOPE,
    bind_count: 1,
};

/// Native successors of the TypeScript service-team option reads. The caller
/// binds `[company_id]` for the team list and `[team_id, company_id]` (or
/// `[company_id, team_id]` for history) for the per-team projections.
pub const RD_SERVICE_TEAM_OPTIONS: &str = "support_rd_service_team_options";
const SQL_SERVICE_TEAM_OPTIONS: &str =
    "SELECT * FROM service_teams WHERE company_id=? ORDER BY name,id";
const READ_SERVICE_TEAM_OPTIONS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_OPTIONS,
    sql: SQL_SERVICE_TEAM_OPTIONS,
    bind_count: 1,
};

pub const RD_SERVICE_TEAM_OPTION_HISTORY: &str = "support_rd_service_team_option_history";
const SQL_SERVICE_TEAM_OPTION_HISTORY: &str =
    "SELECT version,configuration_json,actor_id,created_at FROM service_team_revisions WHERE company_id=? AND team_id=? ORDER BY version DESC LIMIT 100";
const READ_SERVICE_TEAM_OPTION_HISTORY: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_OPTION_HISTORY,
    sql: SQL_SERVICE_TEAM_OPTION_HISTORY,
    bind_count: 2,
};

pub const RD_SERVICE_TEAM_OPTION_HANDLERS: &str = "support_rd_service_team_option_handlers";
const SQL_SERVICE_TEAM_OPTION_HANDLERS: &str =
    "SELECT user_id,responsibility FROM service_team_members WHERE team_id=? AND company_id=? ORDER BY user_id";
const READ_SERVICE_TEAM_OPTION_HANDLERS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_OPTION_HANDLERS,
    sql: SQL_SERVICE_TEAM_OPTION_HANDLERS,
    bind_count: 2,
};

pub const RD_SERVICE_TEAM_OPTION_COVERAGE: &str = "support_rd_service_team_option_coverage";
const SQL_SERVICE_TEAM_OPTION_COVERAGE: &str =
    "SELECT category,scope_kind,scope_node_id FROM service_team_coverage WHERE team_id=? AND company_id=? ORDER BY category,scope_node_id";
const READ_SERVICE_TEAM_OPTION_COVERAGE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_OPTION_COVERAGE,
    sql: SQL_SERVICE_TEAM_OPTION_COVERAGE,
    bind_count: 2,
};

/// Native successors of the TypeScript Support Calendar fixed-SQL reads. The
/// authoritative relations are the Support-owned `support_tickets` and
/// `support_incidents`; the embedded `hr_people` (people_payroll) and
/// `assignments` (identity_access) fragments are closed read-only public
/// projections already authored natively for Support detail reads. The actor
/// predicate is fixed native SQL; only its scalar scope binds cross the wire.
/// Ticket caller binds `[tz, company, branch, branch, department, department,
/// scopes_json, assignment_id, user_id, role, from, to, mode, owner, owner,
/// owner_filter, owner_filter, search, search, limit]`.
pub const RD_CALENDAR_SUPPORT_TICKETS: &str = "support_rd_calendar_support_tickets";
const SQL_CALENDAR_SUPPORT_TICKETS: &str =
    "SELECT t.id,t.title,t.source_record_json,t.target_date due_date,CASE WHEN t.sla_clock_json->>'state'='running' THEN (t.sla_clock_json->>'dueAt')::bigint ELSE NULL END sla_due_at,t.status,t.version,t.branch_id,t.department_id,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=t.company_id AND user_id=t.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name FROM (SELECT s.*,CASE WHEN s.sla_clock_json->>'state'='running' THEN to_char(to_timestamp((s.sla_clock_json->>'dueAt')::bigint/1000.0) AT TIME ZONE ?,'YYYY-MM-DD') ELSE s.due_date END target_date FROM support_tickets s) t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND coalesce(t.department_id,t.branch_id,t.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id) AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND t.status NOT IN ('closed','cancelled') AND t.target_date>=? AND t.target_date<? AND (?='team' OR t.owner_id=? OR t.created_by=?) AND (?::text IS NULL OR t.owner_id IN(SELECT user_id FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE id=? AND company_id=t.company_id)) AND (?='' OR t.title ILIKE '%'||?||'%') ORDER BY t.target_date,t.id LIMIT ?";
const READ_CALENDAR_SUPPORT_TICKETS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_CALENDAR_SUPPORT_TICKETS,
    sql: SQL_CALENDAR_SUPPORT_TICKETS,
    bind_count: 20,
};

/// Incident caller binds `[company, branch, branch, department, department,
/// scopes_json, assignment_id, user_id, role, from, to, mode, owner, owner,
/// owner_filter, owner_filter, search, search, limit]`.
pub const RD_CALENDAR_SUPPORT_INCIDENTS: &str = "support_rd_calendar_support_incidents";
const SQL_CALENDAR_SUPPORT_INCIDENTS: &str =
    "SELECT t.id,t.title,t.due_date,t.status,t.version,t.branch_id,t.department_id FROM support_incidents t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND coalesce(t.department_id,t.branch_id,t.company_id) IN (SELECT jsonb_array_elements_text(?::jsonb)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)) AND t.status NOT IN ('closed','cancelled') AND t.due_date>=? AND t.due_date<? AND (?='team' OR t.owner_id=? OR t.created_by=?) AND (?::text IS NULL OR t.owner_id IN(SELECT user_id FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE id=? AND company_id=t.company_id)) AND (?='' OR t.title ILIKE '%'||?||'%') ORDER BY t.due_date,t.id LIMIT ?";
const READ_CALENDAR_SUPPORT_INCIDENTS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_CALENDAR_SUPPORT_INCIDENTS,
    sql: SQL_CALENDAR_SUPPORT_INCIDENTS,
    bind_count: 19,
};

/// Native successors of the TypeScript Support executive metric projections.
/// The authoritative relations are the Support-owned `support_tickets` and
/// `support_incidents`; the embedded `organization_nodes` (organization) and
/// `assignments` (identity_access) fragments are closed read-only public
/// projections and the POS/Assets/PMS source authorities arrive as scalar id
/// sets from those owners' frozen read ports. The breakdown/overdue label and
/// scope predicates are fixed native SQL; only scalar values cross the wire.
/// Caller binds `[breakdown, breakdown, breakdown, overdue, company, branch,
/// branch, department, department, assignment, user, role, pos_ids_json,
/// asset_ids_json, pms_ids_json, overdue]`.
pub const RD_EXEC_TICKET_METRIC: &str = "support_rd_exec_ticket_metric";
const SQL_EXEC_TICKET_METRIC: &str =
    "SELECT CASE WHEN ?='status' THEN t.status WHEN ?='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=t.branch_id AND n.company_id=t.company_id),'Company-wide') WHEN ?='department' THEN COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=t.department_id AND n.company_id=t.company_id),'Unassigned') WHEN ?=1 THEN 'Overdue SLA' ELSE t.status END label,count(*)::text value FROM support_tickets t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id) AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND (t.source_record_json IS NULL OR (t.source_record_json::jsonb->>'kind'='pos_sale' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='asset' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='pms_record' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb)))) AND t.status NOT IN ('closed','cancelled') AND (?=0 OR (t.sla_clock_json->>'state'='running' AND (t.sla_clock_json->>'dueAt') ~ '^[0-9]+$' AND (t.sla_clock_json->>'dueAt')::bigint < floor(extract(epoch FROM clock_timestamp())*1000)::bigint)) GROUP BY 1 ORDER BY 1";
const READ_EXEC_TICKET_METRIC: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EXEC_TICKET_METRIC,
    sql: SQL_EXEC_TICKET_METRIC,
    bind_count: 16,
};

/// Incident caller binds `[breakdown, breakdown, breakdown, breakdown, company,
/// branch, branch, department, department, assignment, user, role]`.
pub const RD_EXEC_INCIDENT_METRIC: &str = "support_rd_exec_incident_metric";
const SQL_EXEC_INCIDENT_METRIC: &str =
    "SELECT CASE WHEN ?='status' THEN t.status WHEN ?='severity' THEN t.severity WHEN ?='branch' THEN COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=t.branch_id AND n.company_id=t.company_id),'Company-wide') WHEN ?='department' THEN COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=t.department_id AND n.company_id=t.company_id),'Unassigned') ELSE 'Active support incidents' END label,count(*)::text value FROM support_incidents t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)) AND t.status IN ('open','investigating','mitigated') GROUP BY 1 ORDER BY 1";
const READ_EXEC_INCIDENT_METRIC: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EXEC_INCIDENT_METRIC,
    sql: SQL_EXEC_INCIDENT_METRIC,
    bind_count: 12,
};

// Fixed closed public projections from People Payroll and Commerce. The source
// owners author these relation lists; Support only composes them read-only.
// These witnesses are compiled with the registry tests that assert the planned
// statements still carry the exact closed fragments.
#[cfg(test)]
const SQL_HR_ENGAGEMENTS: &str = "(SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements)";
#[cfg(test)]
const SQL_HR_PEOPLE: &str = "(SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people)";
#[cfg(test)]
const SQL_COMMERCE_ORDERS: &str = "(SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders)";

// Fixed order-scope, ticket-actor and source-authority predicates. Only their
// scalar values cross the wire; no caller supplies SQL or a relation name.
#[cfg(test)]
const SQL_ORDER_SCOPE_T: &str =
    "t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?)";
#[cfg(test)]
const SQL_ORDER_SCOPE_O: &str =
    "o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)";
#[cfg(test)]
const SQL_TICKET_READ_POLICY_T: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id) AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read')))";
#[cfg(test)]
const SQL_SOURCE_READ_POLICY_T: &str = "(t.source_record_json IS NULL OR (t.source_record_json::jsonb->>'kind'='pos_sale' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='asset' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='pms_record' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))))";

/// Exact Incident/event/recipient image, scoped to the selected Company.
const SQL_INCIDENT_ATTACHMENT_SOURCE_IMAGE: &str = "SELECT to_jsonb(t)::text image,(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM support_incident_events event WHERE event.incident_id=t.id)::text events,(SELECT jsonb_agg(jsonb_build_object('person',to_jsonb(person),'engagements',(SELECT jsonb_agg(to_jsonb(engagement) ORDER BY engagement.id) FROM (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) engagement WHERE engagement.person_id=person.id AND engagement.company_id=t.company_id)) ORDER BY person.id) FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) person WHERE person.company_id=t.company_id AND person.user_id IN ($1,t.owner_id,t.mitigated_by))::text recipients FROM support_incidents t WHERE t.id=$2 AND t.company_id=$3";

/// Ordered Incident links retaining nullable same-Company tickets.
const SQL_INCIDENT_ATTACHMENT_SOURCE_LINKS: &str = "SELECT to_jsonb(link)::text image,to_jsonb(ticket)::text ticket,ticket.order_id FROM support_incident_tickets link JOIN support_incidents incident ON incident.id=link.incident_id LEFT JOIN support_tickets ticket ON ticket.id=link.ticket_id AND ticket.company_id=incident.company_id WHERE incident.id=$1 AND incident.company_id=$2 ORDER BY link.ticket_id";

/// Opaque incident, events, and projected recipient/engagement images.
#[derive(Eq, PartialEq)]
pub struct IncidentAttachmentSource {
    image: String,
    events: Option<String>,
    recipients: Option<String>,
}

/// Opaque retained incident link and same-Company ticket image. Only the
/// Commerce order selector is exposed for the enclosing owner witness.
#[derive(Eq, PartialEq)]
pub struct IncidentAttachmentSourceLink {
    image: String,
    ticket: Option<String>,
    order_id: Option<String>,
}

impl IncidentAttachmentSourceLink {
    pub fn order_id(&self) -> Option<&str> {
        self.order_id.as_deref()
    }
}

/// Acquire Support's source fence before the caller's first snapshot. The
/// caller also holds the linked Commerce, identity and Files source fences.
pub async fn lock_incident_attachment_owner_sources(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("SUPPORT_INCIDENT_FILE_READ_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(
        "LOCK TABLE support_incidents,support_incident_tickets,support_incident_events,\
         support_tickets,support_ticket_events IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .execute(connection)
    .await
    .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}

/// Observe the exact selected-Company incident on the caller's connection.
pub async fn read_incident_attachment_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    incident: &RecordId,
    user: &UserId,
) -> Result<Option<IncidentAttachmentSource>, sqlx::Error> {
    let row: Option<(String, Option<String>, Option<String>)> =
        sqlx::query_as(SQL_INCIDENT_ATTACHMENT_SOURCE_IMAGE)
            .bind(user.as_str())
            .bind(incident.as_str())
            .bind(company.as_str())
            .fetch_optional(connection)
            .await?;
    Ok(row.map(|(image, events, recipients)| IncidentAttachmentSource {
        image,
        events,
        recipients,
    }))
}

/// Observe links in the original ticket-ID order, retaining even links
/// whose ticket or Commerce selector is absent in the selected Company.
pub async fn read_incident_attachment_source_links(
    connection: &mut PgConnection,
    company: &CompanyId,
    incident: &RecordId,
) -> Result<Vec<IncidentAttachmentSourceLink>, sqlx::Error> {
    let rows: Vec<(String, Option<String>, Option<String>)> =
        sqlx::query_as(SQL_INCIDENT_ATTACHMENT_SOURCE_LINKS)
            .bind(incident.as_str())
            .bind(company.as_str())
            .fetch_all(connection)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(image, ticket, order_id)| IncidentAttachmentSourceLink {
            image,
            ticket,
            order_id,
        })
        .collect())
}

/// Native successor of the TypeScript PMS source-image read used by the
/// private Support attachment before/after witness.
/// The caller binds `[source_id, company_id]` and receives the closed PMS
/// source/property/bank/correction union image. The exact PMS union is carried
/// verbatim; no lock, advisory or audit ledger is attached to this read.
const SQL_ATTACHMENT_PMS_SOURCE_IMAGE: &str =
    "SELECT jsonb_agg(to_jsonb(source) ORDER BY source.kind)::text image FROM (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,\n    p.company_id,p.branch_id,p.name property_name,p.business_date\n  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id\n  UNION ALL\n  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,\n    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id\n  UNION ALL\n  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,\n    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date\n  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) source WHERE source.id=$1 AND source.company_id=$2";

/// The Support ticket row image and its exact linked specialist selectors.
#[derive(Eq, PartialEq)]
pub struct SupportTicketAttachmentSource {
    image: String,
    source_record_json: Option<String>,
    order_id: Option<String>,
    customer_id: Option<String>,
}

impl SupportTicketAttachmentSource {
    pub fn source_record_json(&self) -> Option<&str> {
        self.source_record_json.as_deref()
    }

    pub fn order_id(&self) -> Option<&str> {
        self.order_id.as_deref()
    }

    pub fn customer_id(&self) -> Option<&str> {
        self.customer_id.as_deref()
    }
}

/// Opaque PMS record, transfer, and correction aggregate for source equality.
#[derive(Eq, PartialEq)]
pub struct SupportTicketAttachmentPmsSource(String);

/// Acquire the owner-local relations before the first Holding snapshot.
/// The caller also acquires leases for linked owners and Files authority.
pub async fn lock_support_ticket_attachment_owner_sources(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("SUPPORT_FILE_READ_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(
        "LOCK TABLE support_tickets,support_ticket_events IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .execute(connection)
    .await
    .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}

/// Read a ticket's exact scoped witness on the caller's leased connection.
pub async fn read_support_ticket_attachment_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    ticket: &RecordId,
) -> Result<Option<SupportTicketAttachmentSource>, sqlx::Error> {
    let row: Option<(String, Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as(SQL_TICKET_ATTACHMENT_SOURCE_IMAGE)
            .bind(ticket.as_str())
            .bind(company.as_str())
            .fetch_optional(connection)
            .await?;
    Ok(row.map(
        |(image, source_record_json, order_id, customer_id)| SupportTicketAttachmentSource {
            image,
            source_record_json,
            order_id,
            customer_id,
        },
    ))
}

/// Read the original nullable PMS union aggregate under the caller's PMS leases.
pub async fn read_support_ticket_attachment_pms_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    source: &RecordId,
) -> Result<Option<SupportTicketAttachmentPmsSource>, sqlx::Error> {
    let image: Option<String> =
        sqlx::query_scalar(SQL_ATTACHMENT_PMS_SOURCE_IMAGE)
            .bind(source.as_str())
            .bind(company.as_str())
            .fetch_one(connection)
            .await?;
    Ok(image.map(SupportTicketAttachmentPmsSource))
}

/// Native successors of the TypeScript Sales Support projections. The variable
/// customer-id list is a single JSON bind, so every kind has a fixed bind count
/// and the command-plan route rejects any other arity. Caller binds are the
/// order-scope scalars for `t` and `o`, the ticket-actor policy scalars and the
/// projection's final scalar id(s).
pub const RD_SALES_SUPPORT_COUNTS: &str = "support_rd_sales_support_counts";
const SQL_SALES_SUPPORT_COUNTS: &str = "SELECT t.customer_id,COUNT(*) count FROM support_tickets t JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=t.order_id AND o.company_id=t.company_id AND o.party_id=t.customer_id WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id) AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND t.customer_id IN (SELECT jsonb_array_elements_text(?::jsonb)) AND t.status NOT IN ('closed','cancelled') GROUP BY t.customer_id";
const READ_SALES_SUPPORT_COUNTS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SALES_SUPPORT_COUNTS,
    sql: SQL_SALES_SUPPORT_COUNTS,
    bind_count: 14,
};

pub const RD_SALES_OPEN_SUPPORT_CASES: &str = "support_rd_sales_open_support_cases";
const SQL_SALES_OPEN_SUPPORT_CASES: &str = "SELECT t.id,t.title,t.status,t.due_date FROM support_tickets t JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=t.order_id AND o.company_id=t.company_id AND o.party_id=t.customer_id WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id) AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND t.customer_id=? AND t.status NOT IN ('closed','cancelled') ORDER BY t.updated_at DESC,t.id LIMIT 30";
const READ_SALES_OPEN_SUPPORT_CASES: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SALES_OPEN_SUPPORT_CASES,
    sql: SQL_SALES_OPEN_SUPPORT_CASES,
    bind_count: 14,
};

pub const RD_SALES_CUSTOMER_SOURCE_CASES: &str = "support_rd_sales_customer_source_cases";
const SQL_SALES_CUSTOMER_SOURCE_CASES: &str = "SELECT t.id,t.title,t.status,t.order_id FROM support_tickets t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id) AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND (t.source_record_json IS NULL OR (t.source_record_json::jsonb->>'kind'='pos_sale' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='asset' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='pms_record' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb)))) AND t.customer_id=? ORDER BY t.updated_at DESC,t.id LIMIT 50";
const READ_SALES_CUSTOMER_SOURCE_CASES: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SALES_CUSTOMER_SOURCE_CASES,
    sql: SQL_SALES_CUSTOMER_SOURCE_CASES,
    bind_count: 12,
};

/// Native successor of the TypeScript Support evidence-items read. The caller
/// binds `[ticket_id]` and receives the ticket's evidence rows, including
/// revoked and legally-held rows, composed over the closed read-only Files
/// owner projections. Only the scalar ticket id crosses the wire.
pub const RD_EVIDENCE_ITEMS: &str = "support_rd_evidence_items";
const SQL_EVIDENCE_ITEMS: &str =
    "SELECT a.id,a.original_name,a.media_type,a.bytes,a.checksum_sha256,a.created_at,a.created_by,a.revoked_at,a.legal_hold FROM (SELECT \"id\",\"upload_id\",\"owner_type\",\"owner_id\",\"purpose\",\"object_key\",\"revision\",\"original_name\",\"media_type\",\"bytes\",\"checksum_sha256\",\"created_by\",\"legal_hold\",\"created_at\",\"revoked_at\",\"company_id\",\"detected_media_type\",\"source_state\",\"scanned_at\",\"scanner_definition_at\",\"preview_object_key\",\"preview_media_type\",\"preview_checksum_sha256\",\"preview_bytes\",\"destroyed_at\",\"legacy_sanitized_only\" FROM attachments) a WHERE a.owner_type='support_ticket' AND a.owner_id=? AND (a.company_id IS NULL OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"set_id\",\"attachment_id\",\"upload_intent_id\",\"caption\",\"state\",\"supersedes_link_id\",\"created_by\",\"created_at\",\"expires_at\",\"bound_at\",\"binding_type\",\"binding_id\",\"withdrawn_at\",\"withdrawn_by\",\"withdrawal_reason\" FROM attachment_links) l JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"target_type\",\"target_id\",\"component_kind\",\"component_ref\",\"purpose_key\",\"expected_target_version\",\"policy_version\",\"classification\",\"audience_json\",\"retention_policy_key\",\"retention_policy_version\",\"retain_until\",\"destruction_mode\",\"required_count\",\"max_files\",\"state\",\"created_by\",\"created_at\",\"updated_at\",\"bound_at\",\"bound_command_id\" FROM attachment_sets) s ON s.id=l.set_id WHERE l.attachment_id=a.id AND l.state='bound' AND s.company_id=a.company_id AND s.target_type='support_ticket' AND s.target_id=a.owner_id)) ORDER BY a.created_at,a.id";
const READ_EVIDENCE_ITEMS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EVIDENCE_ITEMS,
    sql: SQL_EVIDENCE_ITEMS,
    bind_count: 1,
};

/// Native successor of the TypeScript Support SLA-alert workspace read. The
/// caller binds `[user_id, company_id, branch_id, branch_id, department_id,
/// department_id]`: the user id leads the `can_ack` eligibility flag, then the
/// owner scope follows. The eligibility/reviewer-count predicates stay fixed
/// native SQL over the closed Identity/People projections; only scalar values
/// cross the wire and no write ledger is attached.
pub const RD_SLA_ALERTS: &str = "support_rd_sla_alerts";
const SQL_SLA_ALERTS: &str =
    "SELECT s.*,t.title,t.company_id,t.branch_id,t.department_id, CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND m.user_id=?) THEN 1 ELSE 0 END can_ack, (SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) recipients FROM support_sla_alerts s JOIN support_tickets t ON t.id=s.ticket_id WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) ORDER BY s.breached_at,s.id";
const READ_SLA_ALERTS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SLA_ALERTS,
    sql: SQL_SLA_ALERTS,
    bind_count: 6,
};

/// Native successor of the TypeScript Support ticket-recipient read. The caller
/// binds `[ticket_id, company_id, branch_id, branch_id, department_id,
/// department_id]`; the eligibility predicate stays fixed native SQL over the
/// closed Identity/People projections and only scalar values cross the wire.
pub const RD_TICKET_RECIPIENTS: &str = "support_rd_ticket_recipients";
const SQL_TICKET_RECIPIENTS: &str =
    "SELECT DISTINCT m.user_id id,p.legal_name name FROM support_tickets t JOIN (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m ON m.company_id=t.company_id JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.company_id=t.company_id AND p.user_id=m.user_id WHERE t.id=? AND t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) ORDER BY p.legal_name";
const READ_TICKET_RECIPIENTS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_RECIPIENTS,
    sql: SQL_TICKET_RECIPIENTS,
    bind_count: 6,
};

/// Native successor of the TypeScript Support-detail customer-contact-notes
/// read. The caller binds `[order_id, company_id]` and receives the active
/// notes on that order, newest occurrence first, over the closed Sales column
/// projection. No lock, advisory or audit ledger is attached to this read.
pub const RD_CUSTOMER_CONTACT_NOTES: &str = "support_rd_customer_contact_notes";
const SQL_CUSTOMER_CONTACT_NOTES: &str =
    "SELECT id,version,channel,occurred_at,body FROM (SELECT \"id\",\"company_id\",\"customer_id\",\"order_id\",\"channel\",\"occurred_at\",\"body\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM customer_contact_notes) customer_contact_notes WHERE order_id=? AND company_id=? AND status='active' ORDER BY occurred_at DESC";
const READ_CUSTOMER_CONTACT_NOTES: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_CUSTOMER_CONTACT_NOTES,
    sql: SQL_CUSTOMER_CONTACT_NOTES,
    bind_count: 2,
};

/// Native successor of the TypeScript service-team members named read used by
/// the service-team handlers. The caller binds `[team_id, company_id]` and
/// receives the member/user id, responsibility and the People legal-name (with
/// a user-id fallback) over the closed People projection. No lock, advisory or
/// audit ledger is attached to this read.
pub const RD_SERVICE_TEAM_MEMBERS_NAMED: &str = "support_rd_service_team_members_named";
const SQL_SERVICE_TEAM_MEMBERS_NAMED: &str =
    "SELECT m.user_id,m.responsibility,COALESCE(p.legal_name,m.user_id) name FROM service_team_members m JOIN service_teams t ON t.id=m.team_id AND t.company_id=m.company_id LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.company_id=m.company_id AND p.user_id=m.user_id AND p.merged_into_id IS NULL WHERE t.id=? AND t.company_id=? AND t.active=1 ORDER BY m.user_id";
const READ_SERVICE_TEAM_MEMBERS_NAMED: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_MEMBERS_NAMED,
    sql: SQL_SERVICE_TEAM_MEMBERS_NAMED,
    bind_count: 2,
};

/// Native successor of the TypeScript work-team coverage witness. The caller
/// binds `[company_id, user_id, branch_id, branch_id, branch_id, branch_id,
/// department_id, department_id]` and receives the first active coverage row;
/// the node projection and team-scope predicates stay fixed native SQL with
/// only scalar values crossing the wire. No lock, advisory or audit ledger is
/// attached to this read.
pub const RD_WORK_TEAM_COVERAGE: &str = "support_rd_work_team_coverage";
const SQL_WORK_TEAM_COVERAGE: &str =
    "SELECT 1 FROM service_team_members m\n    JOIN service_teams t ON t.id=m.team_id AND t.company_id=m.company_id AND t.active=1\n    JOIN service_team_coverage c ON c.team_id=t.id AND c.company_id=t.company_id\n    JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ON n.id=c.scope_node_id AND n.company_id=c.company_id AND n.status='active'\n    LEFT JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) b ON b.id=n.branch_id AND b.company_id=n.company_id AND b.kind='branch'\n    WHERE m.company_id=? AND m.user_id=? AND (\n      (c.scope_kind='holding' AND n.kind='company' AND n.id=m.company_id) OR\n      (c.scope_kind='branch' AND n.kind='branch' AND (CAST(? AS TEXT) IS NULL OR n.id=?)) OR\n      (c.scope_kind='department' AND n.kind='department' AND (n.branch_id IS NULL OR b.status='active') AND (CAST(? AS TEXT) IS NULL OR n.branch_id=?) AND (CAST(? AS TEXT) IS NULL OR n.id=?))\n    ) LIMIT 1";
const READ_WORK_TEAM_COVERAGE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_WORK_TEAM_COVERAGE,
    sql: SQL_WORK_TEAM_COVERAGE,
    bind_count: 8,
};

/// Native successors of the TypeScript active-organization-node scope probes.
/// The company/branch callers bind `[node_id, company_id]`; the department
/// caller binds `[department_id, company_id, branch_id]`. The node kind and the
/// `status='active'` predicate stay fixed native SQL over the closed Organization
/// projection, and the department probe keeps the original
/// `branch_id IS NOT DISTINCT FROM ?` scope match. No lock, advisory or audit
/// ledger is attached to these reads.
pub const RD_SERVICE_SCOPE_COMPANY: &str = "support_rd_service_scope_company";
const SQL_SERVICE_SCOPE_COMPANY: &str =
    "SELECT 1 FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE id=? AND company_id=? AND kind='company' AND status='active'";
const READ_SERVICE_SCOPE_COMPANY: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_SCOPE_COMPANY,
    sql: SQL_SERVICE_SCOPE_COMPANY,
    bind_count: 2,
};

pub const RD_SERVICE_SCOPE_BRANCH: &str = "support_rd_service_scope_branch";
const SQL_SERVICE_SCOPE_BRANCH: &str =
    "SELECT 1 FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active'";
const READ_SERVICE_SCOPE_BRANCH: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_SCOPE_BRANCH,
    sql: SQL_SERVICE_SCOPE_BRANCH,
    bind_count: 2,
};

pub const RD_SERVICE_SCOPE_DEPARTMENT: &str = "support_rd_service_scope_department";
const SQL_SERVICE_SCOPE_DEPARTMENT: &str =
    "SELECT 1 FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE id=? AND company_id=? AND kind='department' AND branch_id IS NOT DISTINCT FROM ? AND status='active'";
const READ_SERVICE_SCOPE_DEPARTMENT: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_SCOPE_DEPARTMENT,
    sql: SQL_SERVICE_SCOPE_DEPARTMENT,
    bind_count: 3,
};

/// Native successor of the TypeScript scoped service-membership probe at
/// `service-access.ts:serviceMember`. The caller binds
/// `[company_id, user_id, branch_id, department_id]` and receives one row when
/// an unrevoked, time-valid assignment covers the requested scope. The closed
/// Identity assignment projection and the active/scope predicates stay fixed
/// native SQL; no lock, advisory or assertion is attached.
pub const RD_SERVICE_MEMBER: &str = "support_rd_service_member";
const SQL_SERVICE_MEMBER: &str =
    "SELECT 1 WHERE EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a WHERE a.company_id=? AND a.user_id=?\n AND a.revoked_at IS NULL AND a.valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND a.valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?)))";
const READ_SERVICE_MEMBER: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_MEMBER,
    sql: SQL_SERVICE_MEMBER,
    bind_count: 4,
};

/// Native successor of the TypeScript company-membership probe at
/// `service-access.ts:companyMember`. The caller binds `[company_id, user_id]`
/// and receives one row for any unrevoked, time-valid assignment in the
/// Company. The closed Identity assignment projection stays fixed native SQL;
/// no lock, advisory or assertion is attached.
pub const RD_COMPANY_MEMBER: &str = "support_rd_company_member";
const SQL_COMPANY_MEMBER: &str =
    "SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL AND valid_from<=(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint) LIMIT 1";
const READ_COMPANY_MEMBER: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_COMPANY_MEMBER,
    sql: SQL_COMPANY_MEMBER,
    bind_count: 2,
};

/// Native successor of the TypeScript service-team option organization-node
/// list. The caller binds `[company_id, branch_id, branch_id, branch_id,
/// department_id, department_id]`; the closed Organization node projection,
/// the active/kind predicates and the branch/department scope fallbacks stay
/// fixed native SQL with only scalar values crossing the wire.
pub const RD_SERVICE_TEAM_OPTION_NODES: &str = "support_rd_service_team_option_nodes";
const SQL_SERVICE_TEAM_OPTION_NODES: &str =
    "SELECT id,kind,display_name,branch_id FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE company_id=? AND status='active' AND kind IN ('company','branch','department') AND (?::text IS NULL OR id=? OR branch_id=?) AND (?::text IS NULL OR id=? OR kind='branch') ORDER BY display_name";
const READ_SERVICE_TEAM_OPTION_NODES: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_OPTION_NODES,
    sql: SQL_SERVICE_TEAM_OPTION_NODES,
    bind_count: 6,
};


/// Native successor of the TypeScript `supportWork` ticket work-list read at
/// `support.ts:25`. The caller binds
/// `[company_id, branch_id, branch_id, department_id, department_id, assignmentId, userId, role]`
/// and receives the owner-scoped, ordered ticket rows. The retired literal is
/// carried verbatim, including the shared eligibility projection and the
/// embedded newline/pad whitespace of `supportAssignmentAccessSql`; no lock,
/// advisory or assertion is added.
pub const RD_TICKET_WORK: &str = "support_rd_ticket_work";
const SQL_TICKET_WORK: &str = "SELECT t.*,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible,(SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.resolved_by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) reviewer_count FROM support_tickets t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND t.source_kind<>'field_service' ORDER BY t.updated_at DESC";
const READ_TICKET_WORK: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_WORK,
    sql: SQL_TICKET_WORK,
    bind_count: 8,
};

/// Native successor of the TypeScript `incidentWork` read at
/// `support-incidents.ts:27`. The caller binds
/// `[userId, company, branch, branch, department, department, assignmentId, userId, role]`
/// and receives the owner-scoped incident work list. The retired literal is
/// carried verbatim, including the 2-space pad and embedded newline of
/// `supportAssignmentAccessSql`; no lock, advisory or assertion is added.
pub const RD_INCIDENT_WORK: &str = "support_rd_incident_work";
const SQL_INCIDENT_WORK: &str = "SELECT t.*,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.mitigated_by\n  AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage')\n  AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id))\n  AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND m.user_id=?) THEN 1 ELSE 0 END reviewer_eligible,(SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.mitigated_by\n  AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage')\n  AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id))\n  AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) reviewer_count FROM support_incidents t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n  AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id))";
const READ_INCIDENT_WORK: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_INCIDENT_WORK,
    sql: SQL_INCIDENT_WORK,
    bind_count: 9,
};

/// Native successor of the TypeScript incident workspace list at
/// `support-incidents.ts:incidentWorkspace`. The caller binds `[company,
/// branch, branch, department, department, assignmentId, userId, role]`; the
/// selected scope, owner access predicate, order and limit stay fixed here.
pub const RD_INCIDENT_WORKSPACE: &str = "support_rd_incident_workspace";
const SQL_INCIDENT_WORKSPACE: &str = "SELECT t.* FROM support_incidents t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n  AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)) ORDER BY t.updated_at DESC,t.id LIMIT 200";
const READ_INCIDENT_WORKSPACE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_INCIDENT_WORKSPACE,
    sql: SQL_INCIDENT_WORKSPACE,
    bind_count: 8,
};

/// Native successor of the TypeScript sales-order ticket list in the incident
/// workspace. The caller binds `[company, branch, branch, department,
/// department]`; the selected scope, source predicate, order and limit stay
/// fixed here.
pub const RD_SALES_TICKET_WORKSPACE: &str = "support_rd_sales_ticket_workspace";
const SQL_SALES_TICKET_WORKSPACE: &str = "SELECT t.id,t.title,t.version,t.status FROM support_tickets t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND t.source_kind='sales_order' ORDER BY t.updated_at DESC,t.id LIMIT 200";
const READ_SALES_TICKET_WORKSPACE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SALES_TICKET_WORKSPACE,
    sql: SQL_SALES_TICKET_WORKSPACE,
    bind_count: 5,
};

/// Native successor of the TypeScript ticket by-id read at
/// `support-ticket-read.ts:32`. The caller binds
/// `[id, company, branch, branch, department, department, assignmentId, userId, role]`
/// and receives the single owner-scoped row. The retired literal is carried
/// verbatim, including the embedded newline/pad whitespace of
/// `supportAssignmentAccessSql`; no lock, advisory or assertion is added.
pub const RD_TICKET_BY_ID: &str = "support_rd_ticket_by_id";
const SQL_TICKET_BY_ID: &str = "SELECT t.*,o.number order_number,p.name customer_name,(SELECT legal_name FROM (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) hr_people WHERE company_id=t.company_id AND user_id=t.owner_id AND merged_into_id IS NULL LIMIT 1) owner_name,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible,(SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.resolved_by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) reviewer_count FROM support_tickets t LEFT JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=t.order_id AND o.company_id=t.company_id LEFT JOIN (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) p ON p.id=t.customer_id AND p.company_id=t.company_id WHERE t.id=? AND t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read')))";
const READ_TICKET_BY_ID: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_BY_ID,
    sql: SQL_TICKET_BY_ID,
    bind_count: 9,
};

/// Single-session read for the Work Projection session port
/// (`PgSessionPorts::session`). Formerly an explicit column select
/// in that adapter (no TS literal remains — the former TS session
/// queries were removed, oracle `rust-support-ticket-read-postgres`);
/// registered here verbatim so the port executes only allow-listed
/// plans. The caller binds `[id, company_id, branch_id, branch_id,
/// department_id, department_id]` (branch/department nullable,
/// duplicated per marker as every registered plan does) and
/// receives the single session row in the selected scope.
pub const RD_SESSION_BY_ID: &str = "support_rd_session_by_id";
const SQL_SESSION_BY_ID: &str = "SELECT id,company_id,branch_id,department_id,ticket_id,ticket_version,requested_for,status,created_by,reviewed_by,expires_at,version FROM support_sessions WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)";
const READ_SESSION_BY_ID: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SESSION_BY_ID,
    sql: SQL_SESSION_BY_ID,
    bind_count: 6,
};

/// Session target-eligibility witness for the Work Projection
/// session port (`PgSessionPorts::target_eligible`): the standalone
/// form of the `session_target_eligible()` fragment (recipient
/// eligibility with owner = requested colleague). The caller binds
/// `[company_id, requested_for, ticket_branch_id,
/// ticket_department_id]` and receives one boolean row.
pub const RD_SESSION_TARGET_ELIGIBLE: &str = "support_rd_session_target_eligible";
const SQL_SESSION_TARGET_ELIGIBLE: &str = "SELECT EXISTS(SELECT 1 FROM assignments a JOIN hr_people p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=? AND a.user_id=? AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=?) OR (a.scope_kind='department' AND a.scope_node_id=?)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))";
const READ_SESSION_TARGET_ELIGIBLE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SESSION_TARGET_ELIGIBLE,
    sql: SQL_SESSION_TARGET_ELIGIBLE,
    bind_count: 4,
};

/// Native successor of the TypeScript incident by-id read at
/// `support-incident-read.ts:31-32`. The caller binds
/// `[actorUserId, id, company, branch, branch, department, department, assignmentId, userId, role]`
/// and receives the single owner-scoped row. The retired literal is carried
/// verbatim, including the embedded newline/pad whitespace of
/// `supportAssignmentAccessSql`; no lock, advisory or assertion is added.
pub const RD_INCIDENT_BY_ID: &str = "support_rd_incident_by_id";
const SQL_INCIDENT_BY_ID: &str = "SELECT t.*,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.mitigated_by\n AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage')\n AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id))\n AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND m.user_id=?) THEN 1 ELSE 0 END reviewer_eligible,(SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.mitigated_by\n AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage')\n AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id))\n AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) reviewer_count\n  FROM support_incidents t WHERE t.id=? AND t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n  AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id))";
const READ_INCIDENT_BY_ID: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_INCIDENT_BY_ID,
    sql: SQL_INCIDENT_BY_ID,
    bind_count: 10,
};

/// Exact live-shape ticket and incident read policies used by the executive
/// evidence sources. The '?'-only parameterized head is byte-identical to the
/// retired TypeScript predicates, including their newline padding; the
/// flattened test constants above stay pinned to their original words only.
const SQL_INCIDENT_READ_POLICY_EVIDENCE_T: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n  AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id))";
const SQL_TICKET_READ_POLICY_EVIDENCE_T: &str = "EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read')))";

/// Native successor of the TypeScript executive Support incident evidence
/// search. The optional query and cursor clauses are NULL-safe fixed bind
/// positions, so every live variant is one owner-authored statement. The
/// caller binds `[company, branch, branch, department, department,
/// assignment, user, role, query, query, cursor_updated, cursor_updated,
/// cursor_updated, cursor_id, limit]`.
pub const RD_EXEC_INCIDENT_EVIDENCE_SEARCH: &str = "support_rd_exec_incident_evidence_search";
const SQL_EXEC_INCIDENT_EVIDENCE_SEARCH: &str = "SELECT t.id,t.title,t.severity,t.status,t.due_date,t.created_at,t.updated_at,t.version\n    FROM support_incidents t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n  AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)) AND t.status IN ('open','investigating','mitigated') AND (?::text IS NULL OR position(lower(?) in lower(t.title||' '||t.severity||' '||t.status||' '||t.id))>0) AND (?::bigint IS NULL OR (t.updated_at<? OR (t.updated_at=? AND t.id>?))) ORDER BY t.updated_at DESC,t.id ASC LIMIT ?";
const READ_EXEC_INCIDENT_EVIDENCE_SEARCH: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EXEC_INCIDENT_EVIDENCE_SEARCH,
    sql: SQL_EXEC_INCIDENT_EVIDENCE_SEARCH,
    bind_count: 15,
};

/// Native successors of the TypeScript executive Support ticket evidence
/// search, one kind per closed projection/state variant. Optional query and
/// cursor values are NULL-safe positional binds; the caller binds 18 values.
pub const RD_EXEC_TICKET_EVIDENCE_SEARCH_OPEN: &str = "support_rd_exec_ticket_evidence_search_open";
const SQL_EXEC_TICKET_EVIDENCE_SEARCH_OPEN: &str = "SELECT t.id,t.title,t.status,t.due_date,t.updated_at,t.version\n    FROM support_tickets t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND (t.source_record_json IS NULL OR (t.source_record_json::jsonb->>'kind'='pos_sale' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='asset' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='pms_record' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb)))) AND t.status NOT IN ('closed','cancelled') AND (?::text IS NULL OR position(lower(?) in lower(concat_ws(' ',t.id,t.title,t.status,t.due_date)))>0) AND (?::bigint IS NULL OR (t.updated_at<? OR (t.updated_at=? AND t.id>?))) ORDER BY t.updated_at DESC,t.id ASC LIMIT ?";
const READ_EXEC_TICKET_EVIDENCE_SEARCH_OPEN: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EXEC_TICKET_EVIDENCE_SEARCH_OPEN,
    sql: SQL_EXEC_TICKET_EVIDENCE_SEARCH_OPEN,
    bind_count: 18,
};
pub const RD_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE: &str = "support_rd_exec_ticket_evidence_search_overdue";
const SQL_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE: &str = "SELECT t.id,t.title,t.status,t.due_date,t.updated_at,t.version,t.sla_clock_json->>'state' sla_state,t.sla_clock_json->>'dueAt' sla_due_at\n    FROM support_tickets t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND (t.source_record_json IS NULL OR (t.source_record_json::jsonb->>'kind'='pos_sale' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='asset' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='pms_record' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb)))) AND t.status NOT IN ('closed','cancelled') AND t.sla_clock_json->>'state'='running' AND CASE\n    WHEN t.sla_clock_json->>'dueAt' ~ '^[0-9]+$'\n      THEN (t.sla_clock_json->>'dueAt')::numeric < floor(extract(epoch FROM clock_timestamp())*1000)::numeric\n    ELSE FALSE END AND (?::text IS NULL OR position(lower(?) in lower(concat_ws(' ',t.id,t.title,t.status,t.due_date),t.sla_clock_json->>'state',t.sla_clock_json->>'dueAt'))>0) AND (?::bigint IS NULL OR (t.updated_at<? OR (t.updated_at=? AND t.id>?))) ORDER BY t.updated_at DESC,t.id ASC LIMIT ?";
const READ_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE,
    sql: SQL_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE,
    bind_count: 18,
};

/// Native successors of the TypeScript executive Support ticket by-id
/// evidence reads. The caller binds
/// `[id, company, branch, branch, department, department, assignment, user,
/// role, pos_ids_json, asset_ids_json, pms_ids_json]`.
pub const RD_EXEC_TICKET_EVIDENCE_READ_OPEN: &str = "support_rd_exec_ticket_evidence_read_open";
const SQL_EXEC_TICKET_EVIDENCE_READ_OPEN: &str = "SELECT t.id,t.title,t.status,t.due_date,t.updated_at,t.version\n    FROM support_tickets t WHERE t.id=? AND t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND (t.source_record_json IS NULL OR (t.source_record_json::jsonb->>'kind'='pos_sale' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='asset' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='pms_record' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb)))) AND t.status NOT IN ('closed','cancelled') LIMIT 1";
const READ_EXEC_TICKET_EVIDENCE_READ_OPEN: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EXEC_TICKET_EVIDENCE_READ_OPEN,
    sql: SQL_EXEC_TICKET_EVIDENCE_READ_OPEN,
    bind_count: 12,
};
pub const RD_EXEC_TICKET_EVIDENCE_READ_OVERDUE: &str = "support_rd_exec_ticket_evidence_read_overdue";
const SQL_EXEC_TICKET_EVIDENCE_READ_OVERDUE: &str = "SELECT t.id,t.title,t.status,t.due_date,t.updated_at,t.version,t.sla_clock_json->>'state' sla_state,t.sla_clock_json->>'dueAt' sla_due_at\n    FROM support_tickets t WHERE t.id=? AND t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND (t.source_record_json IS NULL OR (t.source_record_json::jsonb->>'kind'='pos_sale' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='asset' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb))) OR (t.source_record_json::jsonb->>'kind'='pms_record' AND t.source_record_json::jsonb->>'id' IN (SELECT jsonb_array_elements_text(?::jsonb)))) AND t.status NOT IN ('closed','cancelled') AND t.sla_clock_json->>'state'='running' AND CASE\n    WHEN t.sla_clock_json->>'dueAt' ~ '^[0-9]+$'\n      THEN (t.sla_clock_json->>'dueAt')::numeric < floor(extract(epoch FROM clock_timestamp())*1000)::numeric\n    ELSE FALSE END LIMIT 1";
const READ_EXEC_TICKET_EVIDENCE_READ_OVERDUE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EXEC_TICKET_EVIDENCE_READ_OVERDUE,
    sql: SQL_EXEC_TICKET_EVIDENCE_READ_OVERDUE,
    bind_count: 12,
};

/// Native successor of the TypeScript Support evidence eligibility witness.
/// The caller binds `[ticket_id, owner_user_id]` and receives one `ok` row
/// only when the current owner employment/assignment still permits evidence.
pub const RD_EVIDENCE_ELIGIBILITY: &str = "support_rd_evidence_eligibility";
const SQL_EVIDENCE_ELIGIBILITY: &str = "SELECT 1 AS ok FROM support_tickets t WHERE t.id=? AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=?::text AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))";
const READ_EVIDENCE_ELIGIBILITY: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_EVIDENCE_ELIGIBILITY,
    sql: SQL_EVIDENCE_ELIGIBILITY,
    bind_count: 2,
};

/// Native caller-unit assertions for Support evidence. The axum guard route
/// returns the fixed boolean condition; the caller hands it to the unchanged
/// Workflow assertion writer on its own open unit. No SQL is accepted.
pub struct NativeSupportGuard {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}
pub const GD_EVIDENCE_MANAGER: &str = "support_gd_evidence_manager";
const GUARD_EVIDENCE_MANAGER: NativeSupportGuard = NativeSupportGuard {
    kind: GD_EVIDENCE_MANAGER,
    condition: "EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=? AND t.company_id=? AND t.version=? AND t.status IN ('open','in_progress','waiting_customer') AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=?::text AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))))",
    bind_count: 8,
};
pub const GD_EVIDENCE_OWNER: &str = "support_gd_evidence_owner";
const GUARD_EVIDENCE_OWNER: NativeSupportGuard = NativeSupportGuard {
    kind: GD_EVIDENCE_OWNER,
    condition: "EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=? AND t.company_id=? AND t.version=? AND t.status IN ('open','in_progress','waiting_customer') AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND t.owner_id=?)",
    bind_count: 8,
};

/// Native successor of the TypeScript source-version guard at
/// `support-ticket-read.ts:supportTicketSourceGuards`. The caller binds
/// `[id, version, company, assignmentId, userId, role]`; the ticket identity
/// and owner read predicate are fixed here. The caller keeps its own row lock.
pub const GD_TICKET_VERSION_ACCESS: &str = "support_gd_ticket_version_access";
const GUARD_TICKET_VERSION_ACCESS: NativeSupportGuard = NativeSupportGuard {
    kind: GD_TICKET_VERSION_ACCESS,
    condition: "EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=? AND t.version=? AND t.company_id=? AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))))",
    bind_count: 6,
};


/// Native successor of the portal attachment incident version guard retired
/// from `support-server/adapters/attachments-portal-facts.ts`. The caller binds
/// `[incidentId, companyId, version]` on its own open unit.
pub const GD_ATTACHMENT_INCIDENT_VERSION: &str = "support_gd_attachment_incident_version";
const GUARD_ATTACHMENT_INCIDENT_VERSION: NativeSupportGuard = NativeSupportGuard {
    kind: GD_ATTACHMENT_INCIDENT_VERSION,
    condition: "EXISTS(SELECT 1 FROM support_incidents WHERE id=? AND company_id=? AND version=?)",
    bind_count: 3,
};

/// Native successor of the service-team authority snapshot read retired from
/// `service-access.ts`. The caller binds four Company scalars; the closed team
/// sets, handbook-editor projection and JSON aggregate stay fixed native SQL.
pub const RD_SERVICE_TEAM_SNAPSHOT: &str = "support_rd_service_team_snapshot";
const SQL_SERVICE_TEAM_SNAPSHOT: &str = r#"SELECT jsonb_build_object(
 'teams',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'version',version,'active',active)) FROM (SELECT * FROM service_teams WHERE company_id=? ORDER BY id)),
 'members',(SELECT erpx_json_array_agg(jsonb_build_object('team',team_id,'user',user_id,'role',responsibility)) FROM (SELECT * FROM service_team_members WHERE company_id=? ORDER BY team_id,user_id)),
 'coverage',(SELECT erpx_json_array_agg(jsonb_build_object('team',team_id,'category',category,'kind',scope_kind,'node',scope_node_id)) FROM (SELECT * FROM service_team_coverage WHERE company_id=? ORDER BY category,scope_kind,scope_node_id)),
 'editors',(SELECT erpx_json_array_agg(user_id) FROM (SELECT user_id FROM (SELECT "company_id","user_id","granted_by","granted_at" FROM handbook_editors) handbook_editors WHERE company_id=? ORDER BY user_id))
) snapshot"#;
const READ_SERVICE_TEAM_SNAPSHOT: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_SERVICE_TEAM_SNAPSHOT,
    sql: SQL_SERVICE_TEAM_SNAPSHOT,
    bind_count: 4,
};

/// Native successors of the executable shapes of the POS `readableRecordSourceIds`
/// public port (`records-source-facts.ts`), consumed by Support's ticket-source
/// id sets. The caller binds `[company_id, branch_id, branch_id, department_id,
/// department_id, assignment_id, user_id, role]`; the department binds are the
/// gate-null values on this path (the port returns its FALSE shape, which the
/// caller keeps skipping without preparing, whenever `pos.read` is absent or a
/// department is selected). The enforced kind carries the materialized
/// purchase-clock CTE and the frozen `pos` history capability probe verbatim;
/// disabled/shadow collapse to the plain kind. The PMS projection stays on its
/// retained TypeScript prepare path and is not registered here.
pub const RD_TICKET_SOURCE_POS_IDS: &str = "support_rd_ticket_source_pos_ids";
const SQL_TICKET_SOURCE_POS_IDS: &str =
    "SELECT s.id FROM pos_sales s WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'pos.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))";
const READ_TICKET_SOURCE_POS_IDS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_SOURCE_POS_IDS,
    sql: SQL_TICKET_SOURCE_POS_IDS,
    bind_count: 8,
};

pub const RD_TICKET_SOURCE_POS_IDS_ENFORCED: &str = "support_rd_ticket_source_pos_ids_enforced";
const SQL_TICKET_SOURCE_POS_IDS_ENFORCED: &str =
    "WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT s.id FROM pos_sales s CROSS JOIN purchase_clock WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR NULL::text=?) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=purchase_clock.observed_at AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=purchase_clock.observed_at\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1))) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'pos.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=NULL::text))";
const READ_TICKET_SOURCE_POS_IDS_ENFORCED: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_SOURCE_POS_IDS_ENFORCED,
    sql: SQL_TICKET_SOURCE_POS_IDS_ENFORCED,
    bind_count: 8,
};

/// Native successors of the PMS `readablePmsSourceIds` set projection
/// (`pms/source.ts`), consumed by Support's ticket-source id sets. The PMS
/// producer renders exactly these two fixed shapes: the snapshot permission
/// groups cross as scalar binds (allow flags for the room/stay/guest/night
/// groups and none/open/cashier-scoped range binds for refund/transfer/shift
/// with the owner-match CASE), the assignment bind is always present as a
/// duplicated null-or-id pair, and the enforced form carries the materialized
/// purchase-clock CTE and the frozen `pms.front-desk` history probe. Caller
/// binds are `[user_id, company_id, branch_id, branch_id, room_flag,
/// stay_flag, guest_flag, refund_mode, transfer_mode, shift_mode, night_flag,
/// assignment_id, assignment_id]`. The FALSE gate shape is not registered:
/// the caller keeps skipping it without preparing, as before. The kinds live
/// in the Support registry because the Support caller already plans through
/// the Support command-plan route, while the PMS bridge is internal to PMS
/// with its own configuration and no cross-owner public export.
pub const RD_TICKET_SOURCE_PMS_IDS: &str = "support_rd_ticket_source_pms_ids";
const SQL_TICKET_SOURCE_PMS_IDS: &str = r#"SELECT pr.id FROM (SELECT ?::text user_id) recipient CROSS JOIN (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr WHERE pr.company_id=? AND TRUE
      AND (?::text IS NULL OR pr.branch_id=?) AND ((?=1 AND pr.kind IN ('room','task','block')) OR (?=1 AND pr.kind IN ('stay','reservation')) OR (?=1 AND pr.kind='guest_account') OR (pr.kind IN ('refund','correction') AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'requestedBy'=recipient.user_id ELSE FALSE END)) OR (pr.kind='transfer' AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'recordedBy'=recipient.user_id ELSE FALSE END)) OR (pr.kind='shift' AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'userId'=recipient.user_id ELSE FALSE END)) OR (?=1 AND pr.kind='night'))
      AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=recipient.user_id AND pa.company_id=pr.company_id
    AND (?::text IS NULL OR pa.id=?::text)
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    ))"#;
const READ_TICKET_SOURCE_PMS_IDS: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_SOURCE_PMS_IDS,
    sql: SQL_TICKET_SOURCE_PMS_IDS,
    bind_count: 13,
};

pub const RD_TICKET_SOURCE_PMS_IDS_ENFORCED: &str = "support_rd_ticket_source_pms_ids_enforced";
const SQL_TICKET_SOURCE_PMS_IDS_ENFORCED: &str = r#"WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT pr.id FROM (SELECT ?::text user_id) recipient CROSS JOIN (SELECT r.id,r.property_id,r.kind,r.data_json::jsonb data,r.version,r.updated_at,
    p.company_id,p.branch_id,p.name property_name,p.business_date
  FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
  UNION ALL
  SELECT t.id,t.property_id,'transfer',jsonb_build_object('state',t.state,'recordedBy',t.recorded_by,
    'guestAccountId',t.guest_account_id),t.version,t.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_transfer_requests t JOIN pms_properties p ON p.id=t.property_id AND p.company_id=t.company_id
  UNION ALL
  SELECT c.id,c.property_id,'correction',jsonb_build_object('state',c.status,'requestedBy',c.requested_by,
    'guestAccountId',c.guest_account_id),c.version,c.updated_at,p.company_id,p.branch_id,p.name,p.business_date
  FROM pms_charge_corrections c JOIN pms_properties p ON p.id=c.property_id AND p.company_id=c.company_id) pr CROSS JOIN purchase_clock WHERE pr.company_id=? AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pr.company_id AND starts_at<=purchase_clock.observed_at AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=pr.company_id AND retained_at<=purchase_clock.observed_at
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)))
      AND (?::text IS NULL OR pr.branch_id=?) AND ((?=1 AND pr.kind IN ('room','task','block')) OR (?=1 AND pr.kind IN ('stay','reservation')) OR (?=1 AND pr.kind='guest_account') OR (pr.kind IN ('refund','correction') AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'requestedBy'=recipient.user_id ELSE FALSE END)) OR (pr.kind='transfer' AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'recordedBy'=recipient.user_id ELSE FALSE END)) OR (pr.kind='shift' AND (CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'userId'=recipient.user_id ELSE FALSE END)) OR (?=1 AND pr.kind='night'))
      AND EXISTS(SELECT 1 FROM assignments pa WHERE pa.user_id=recipient.user_id AND pa.company_id=pr.company_id
    AND (?::text IS NULL OR pa.id=?::text)
    AND pa.revoked_at IS NULL AND iam_assignment_active(pa.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(pa.user_id,pa.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND pa.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND pa.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint
    AND (pa.scope_kind='holding' OR (pa.scope_kind='branch' AND pa.scope_node_id=pr.branch_id))
    AND EXISTS(SELECT 1 FROM organization_nodes pn WHERE pn.id=pr.branch_id AND pn.company_id=pr.company_id AND pn.status='active')
    AND (iam_role_allows(pa.role,pa.company_id,'pms.read') OR (iam_role_allows(pa.role,pa.company_id,'finance.read') AND pr.kind IN ('guest_account','transfer'))) AND (
      (pr.kind IN ('room','task','block') AND (iam_role_allows(pa.role,pa.company_id,'pms.housekeeping') OR iam_role_allows(pa.role,pa.company_id,'pms.inspect') OR iam_role_allows(pa.role,pa.company_id,'pms.maintenance')))
      OR (pr.kind IN ('stay','reservation') AND (iam_role_allows(pa.role,pa.company_id,'pms.frontdesk') OR iam_role_allows(pa.role,pa.company_id,'pms.reservations') OR iam_role_allows(pa.role,pa.company_id,'pms.cashier')))
      OR (pr.kind='guest_account' AND (iam_role_allows(pa.role,pa.company_id,'pms.cashier') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
      OR (pr.kind IN ('refund','correction') AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'requestedBy'=pa.user_id)))
      OR (pr.kind='transfer' AND (iam_role_allows(pa.role,pa.company_id,'finance.approve') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'recordedBy'=pa.user_id)))
      OR (pr.kind='shift' AND (iam_role_allows(pa.role,pa.company_id,'pms.approve') OR iam_role_allows(pa.role,pa.company_id,'pms.audit') OR (iam_role_allows(pa.role,pa.company_id,'pms.cashier') AND pr.data->>'userId'=pa.user_id)))
      OR (pr.kind='night' AND (iam_role_allows(pa.role,pa.company_id,'pms.audit') OR iam_role_allows(pa.role,pa.company_id,'pms.reports')))
    ))"#;
const READ_TICKET_SOURCE_PMS_IDS_ENFORCED: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_SOURCE_PMS_IDS_ENFORCED,
    sql: SQL_TICKET_SOURCE_PMS_IDS_ENFORCED,
    bind_count: 13,
};

const STATEMENTS: &[NativeSupportReadStatement] = &[
    READ_SERVICE_TEAM_SNAPSHOT,
    READ_SERVICE_COVERAGE_HISTORY,
    READ_SERVICE_TEAM_COVERAGE,
    READ_SERVICE_TEAM_NAME,
    READ_TICKET_PORTAL_RESPONSE,
    READ_TICKET_PORTAL_ACKNOWLEDGED_AT,
    READ_TICKET_PORTAL_DECISION_REPLAY,
    READ_TICKET_PORTAL_RESPONSE_REPLAY,
    READ_TICKET_PORTAL_TICKET_IMAGE,
    READ_TICKET_EVENT_HISTORY,
    READ_INCIDENT_EVENT_HISTORY,
    READ_TICKET_INCIDENT_LINKS,
    READ_INCIDENT_TICKET_LINKS,
    READ_INCIDENT_TICKET_CANDIDATES,
    READ_SLA_WORKSPACE_TICKETS,
    READ_SLA_POLICY_POINT,
    READ_SLA_POLICY_APPROVED,
    READ_SLA_POLICY_WORKSPACE,
    READ_SLA_POLICY_WORK,
    READ_PORTAL_BINDINGS_INSTALLED,
    READ_TICKET_PORTAL_INSTALLED,
    READ_SUPPORT_PACKAGE_PORTAL_BINDINGS,
    READ_SUPPORT_PACKAGE_OBLIGATION_FACTS,
    READ_TICKET_SOURCE_IMAGE,
    READ_ATTACHMENT_MIGRATION_SCOPE,
    READ_SERVICE_TEAM_OPTIONS,
    READ_SERVICE_TEAM_OPTION_HISTORY,
    READ_SERVICE_TEAM_OPTION_HANDLERS,
    READ_SERVICE_TEAM_OPTION_COVERAGE,
    READ_CALENDAR_SUPPORT_TICKETS,
    READ_CALENDAR_SUPPORT_INCIDENTS,
    READ_EXEC_TICKET_METRIC,
    READ_EXEC_INCIDENT_METRIC,
    READ_SALES_SUPPORT_COUNTS,
    READ_SALES_OPEN_SUPPORT_CASES,
    READ_SALES_CUSTOMER_SOURCE_CASES,
    READ_EVIDENCE_ITEMS,
    READ_SLA_ALERTS,
    READ_TICKET_RECIPIENTS,
    READ_CUSTOMER_CONTACT_NOTES,
    READ_SERVICE_TEAM_MEMBERS_NAMED,
    READ_WORK_TEAM_COVERAGE,
    READ_SERVICE_SCOPE_COMPANY,
    READ_SERVICE_SCOPE_BRANCH,
    READ_SERVICE_SCOPE_DEPARTMENT,
    READ_SERVICE_MEMBER,
    READ_COMPANY_MEMBER,
    READ_SERVICE_TEAM_OPTION_NODES,
    READ_TICKET_WORK,
    READ_TICKET_BY_ID,
    READ_INCIDENT_BY_ID,
    READ_INCIDENT_WORK,
    READ_INCIDENT_WORKSPACE,
    READ_SALES_TICKET_WORKSPACE,
    READ_EXEC_INCIDENT_EVIDENCE_SEARCH,
    READ_EXEC_TICKET_EVIDENCE_SEARCH_OPEN,
    READ_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE,
    READ_EXEC_TICKET_EVIDENCE_READ_OPEN,
    READ_EXEC_TICKET_EVIDENCE_READ_OVERDUE,
    READ_EVIDENCE_ELIGIBILITY,
    READ_TICKET_PORTAL_IMAGE_FULL,
    READ_TICKET_PORTAL_IMAGE_CORE,
    READ_TICKET_PORTAL_BINDING,
    READ_TICKET_PORTAL_WORKSPACE,
    READ_TICKET_PORTAL_CUSTOMER_BINDING,
    READ_TICKET_PORTAL_CUSTOMER_BINDING_PROD,
    READ_TICKET_SOURCE_POS_IDS,
    READ_TICKET_SOURCE_POS_IDS_ENFORCED,
    READ_TICKET_SOURCE_PMS_IDS,
    READ_TICKET_SOURCE_PMS_IDS_ENFORCED,
    READ_SESSION_BY_ID,
    READ_SESSION_TARGET_ELIGIBLE,
];

/// Native successor of the TypeScript `supportTicketPortalValidBindings`
/// subquery. The head is composed only inside the fixed-arity kinds below
/// (staff by id 1 bind, verified customer identity 4 binds, staff workspace
/// scope 9 binds); no dynamic fragment kind is registered, so no caller can
/// append a tail shape or smuggle a different arity through the plan route.
pub const RD_TICKET_PORTAL_VALID_BINDINGS: &str = "support_rd_ticket_portal_valid_bindings";
macro_rules! sql_ticket_portal_valid_bindings {
    () => {
        "SELECT binding.* FROM support_ticket_portal_bindings binding JOIN support_tickets ticket ON ticket.id=binding.ticket_id AND ticket.company_id=binding.company_id AND ticket.source_kind<>'field_service' AND binding.source_identity=jsonb_build_object('companyId',ticket.company_id,'branchId',ticket.branch_id,'departmentId',ticket.department_id,'sourceKind',ticket.source_kind,'orderId',ticket.order_id,'customerId',ticket.customer_id,'sourceRecord',ticket.source_record_json) JOIN command_receipts birth ON birth.command_id=binding.prepare_command_id AND birth.operation='support.ticket-portal.prepare' AND birth.record_id=binding.id AND birth.actor_id=binding.prepared_by AND birth.authority_json::jsonb->>'companyId'=binding.company_id AND birth.result_json::jsonb->>'id'=binding.id AND birth.result_json::jsonb->>'status'='draft' AND birth.result_json::jsonb->>'version'='1'"
    };
}
const SQL_TICKET_PORTAL_VALID_BINDINGS: &str = sql_ticket_portal_valid_bindings!();

/// Native successor of the TypeScript `ticketPortalBinding` staff read. The
/// caller binds `[binding_id]`; the valid-binding head is the exact retired
/// fragment and the outer by-id tail is fixed here, so no caller SQL remains.
pub const RD_TICKET_PORTAL_BINDING: &str = "support_rd_ticket_portal_binding";
const SQL_TICKET_PORTAL_BINDING: &str = concat!(
    "SELECT * FROM (",
    sql_ticket_portal_valid_bindings!(),
    ") binding WHERE binding.id=?"
);
const READ_TICKET_PORTAL_BINDING: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_BINDING,
    sql: SQL_TICKET_PORTAL_BINDING,
    bind_count: 1,
};

/// Native successor of the TypeScript staff ticket-portal workspace read. The
/// caller binds `[company_id, branch_id, branch_id, department_id,
/// department_id, ticket_id, ticket_id, binding_id, binding_id]`; the
/// valid-binding head, ticket join, ordered filter and limit stay fixed here.
pub const RD_TICKET_PORTAL_WORKSPACE: &str = "support_rd_ticket_portal_workspace";
const SQL_TICKET_PORTAL_WORKSPACE: &str = concat!(
    "SELECT binding.* FROM (",
    sql_ticket_portal_valid_bindings!(),
    ") binding JOIN support_tickets ticket ON ticket.id=binding.ticket_id WHERE binding.company_id=? AND (?::text IS NULL OR ticket.branch_id=?) AND (?::text IS NULL OR ticket.department_id=?) AND (?::text IS NULL OR binding.ticket_id=?) AND (?::text IS NULL OR binding.id=?) ORDER BY binding.updated_at DESC,binding.id LIMIT 100"
);
const READ_TICKET_PORTAL_WORKSPACE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_WORKSPACE,
    sql: SQL_TICKET_PORTAL_WORKSPACE,
    bind_count: 9,
};

/// Native successor of the TypeScript static purchase half of the portal
/// customer public scope. The environment-dependent scheduled-feature half
/// stays in TypeScript so no deployment policy is frozen here. The scope owns
/// the materialized clock CTE and the two history capability probes; it is
/// composed only inside the fixed-arity customer-binding kinds (4/4/5 binds)
/// and is not registered as a plannable fragment kind.
pub const RD_TICKET_PORTAL_CUSTOMER_PURCHASE: &str = "support_rd_ticket_portal_customer_purchase";
macro_rules! sql_ticket_portal_customer_purchase {
    () => {
        "EXISTS(WITH support_portal_clock AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM support_portal_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=binding.company_id AND starts_at<=support_portal_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=binding.company_id AND retained_at<=support_portal_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='support' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=binding.company_id AND starts_at<=support_portal_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=binding.company_id AND retained_at<=support_portal_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='support-portal' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=binding.company_id AND starts_at<=support_portal_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=binding.company_id AND retained_at<=support_portal_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='support' AND parent.package_version IN (1)))))"
    };
}
const SQL_TICKET_PORTAL_CUSTOMER_PURCHASE: &str = sql_ticket_portal_customer_purchase!();

/// Native successor of the TypeScript verified-customer binding read. The
/// caller binds `[user_id, binding_id, email, now]`; the valid-binding head,
/// identity join, approved/expiry tail and purchase scope stay fixed here.
/// The scheduled-feature half follows the Projects audience dispatch: the
/// plain kind bakes `TRUE` (non-production), the `_PROD` kind bakes `FALSE`
/// (production, non-release `support` module) and the `_ENG` template slot
/// is spliced only after strict reconstruction of the engineering render.
pub const RD_TICKET_PORTAL_CUSTOMER_BINDING: &str = "support_rd_ticket_portal_customer_binding";
const SQL_TICKET_PORTAL_CUSTOMER_BINDING: &str = concat!(
    "SELECT binding.* FROM (",
    sql_ticket_portal_valid_bindings!(),
    ") binding JOIN support_ticket_portal_identities identity ON identity.binding_id=binding.id AND identity.user_id=? AND identity.email=binding.email WHERE binding.id=? AND binding.email=? AND binding.status='approved' AND binding.expires_at>? AND (",
    sql_ticket_portal_customer_purchase!(),
    " AND TRUE)"
);
const READ_TICKET_PORTAL_CUSTOMER_BINDING: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_CUSTOMER_BINDING,
    sql: SQL_TICKET_PORTAL_CUSTOMER_BINDING,
    bind_count: 4,
};
pub const RD_TICKET_PORTAL_CUSTOMER_BINDING_PROD: &str =
    "support_rd_ticket_portal_customer_binding_prod";
const SQL_TICKET_PORTAL_CUSTOMER_BINDING_PROD: &str = concat!(
    "SELECT binding.* FROM (",
    sql_ticket_portal_valid_bindings!(),
    ") binding JOIN support_ticket_portal_identities identity ON identity.binding_id=binding.id AND identity.user_id=? AND identity.email=binding.email WHERE binding.id=? AND binding.email=? AND binding.status='approved' AND binding.expires_at>? AND (",
    sql_ticket_portal_customer_purchase!(),
    " AND FALSE)"
);
const READ_TICKET_PORTAL_CUSTOMER_BINDING_PROD: NativeSupportReadStatement =
    NativeSupportReadStatement {
        kind: RD_TICKET_PORTAL_CUSTOMER_BINDING_PROD,
        sql: SQL_TICKET_PORTAL_CUSTOMER_BINDING_PROD,
        bind_count: 4,
    };
pub const RD_TICKET_PORTAL_CUSTOMER_BINDING_ENG: &str =
    "support_rd_ticket_portal_customer_binding_eng";
const SQL_TICKET_PORTAL_CUSTOMER_BINDING_ENG: &str = concat!(
    "SELECT binding.* FROM (",
    sql_ticket_portal_valid_bindings!(),
    ") binding JOIN support_ticket_portal_identities identity ON identity.binding_id=binding.id AND identity.user_id=? AND identity.email=binding.email WHERE binding.id=? AND binding.email=? AND binding.status='approved' AND binding.expires_at>? AND (",
    sql_ticket_portal_customer_purchase!(),
    " AND __ENG_SCHEDULED__)"
);

/// The compiled release artifact version the engineering scheduled render
/// must carry; `unbuilt` outside a built release artifact.
fn customer_binding_artifact_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            serde_json::from_str::<serde_json::Value>(include_str!(
                "../../../../../platform/catalogue/src/release-artifact.json"
            ))
            .ok()
            .and_then(|value| value.get("softwareVersion")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unbuilt".to_owned())
        })
        .as_str()
}

fn customer_binding_is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn customer_binding_extract_literal<'a>(s: &'a str, marker: &str) -> Option<&'a str> {
    let start = s.find(marker)? + marker.len();
    let rest = &s[start..];
    let stop = rest.find('\'')?;
    Some(&rest[..stop])
}

fn customer_binding_validate_roster_identity(identity: &str) -> bool {
    let Some(rest) = identity.strip_prefix(
        "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=",
    ) else {
        return false;
    };
    const MS_END: &str = " AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND (";
    let Some(ms_end) = rest.find(MS_END) else {
        return false;
    };
    let ms_str = &rest[..ms_end];
    let Ok(ms) = ms_str.parse::<u64>() else {
        return false;
    };
    if ms == 0 || ms > 9007199254740991 || ms.to_string() != ms_str {
        return false;
    }
    let Some(entries_str) = rest[ms_end + MS_END.len()..].strip_suffix(")))") else {
        return false;
    };
    let mut rest_entries = entries_str;
    let mut count = 0;
    let mut tokens: Vec<&str> = Vec::new();
    let mut oids: Vec<u64> = Vec::new();
    loop {
        let Some(r1) = rest_entries.strip_prefix("(d.datname='erpx_dev_rust_") else {
            return false;
        };
        let Some(tok_end) = r1.find("' AND d.oid=") else {
            return false;
        };
        let token = &r1[..tok_end];
        if !customer_binding_is_lower_hex(token, 32) || tokens.contains(&token) {
            return false;
        }
        let r2 = &r1[tok_end + "' AND d.oid=".len()..];
        const OID_END: &str =
            "::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:";
        let Some(oid_end) = r2.find(OID_END) else {
            return false;
        };
        let oid_str = &r2[..oid_end];
        let Ok(oid) = oid_str.parse::<u64>() else {
            return false;
        };
        if oid == 0 || oid > 4294967295 || oid.to_string() != oid_str || oids.contains(&oid) {
            return false;
        }
        let r3 = &r2[oid_end + OID_END.len()..];
        let Some(tok2_end) = r3.find("')") else {
            return false;
        };
        if &r3[..tok2_end] != token {
            return false;
        }
        tokens.push(token);
        oids.push(oid);
        count += 1;
        let after = &r3[tok2_end + 2..];
        if after.is_empty() {
            break;
        }
        let Some(next) = after.strip_prefix(" OR ") else {
            return false;
        };
        rest_entries = next;
    }
    count == 3
}

fn customer_binding_validate_eng_scheduled(scheduled: &str, artifact: &str) -> bool {
    if scheduled.is_empty() || scheduled.len() > 32768 || scheduled.contains('?') {
        return false;
    }
    const FENCE: &str = "/*erpx-native-engineering-fence*/";
    if scheduled.matches(FENCE).count() > 1 {
        return false;
    }
    let ban_checked = scheduled.replace(FENCE, "");
    if ban_checked.contains(';')
        || ban_checked.contains("--")
        || ban_checked.contains("/*")
        || ban_checked.contains("*/")
    {
        return false;
    }
    const PREFIX: &str = "(SELECT (FALSE OR (";
    if !scheduled.starts_with(PREFIX)
        || !scheduled.ends_with(
            "FROM (SELECT binding.company_id::text company_id) engineering_subject)",
        )
    {
        return false;
    }
    let (Some(run), Some(fingerprint), Some(version), Some(manifest)) = (
        customer_binding_extract_literal(scheduled, "engineering.run_id='"),
        customer_binding_extract_literal(scheduled, "engineering.source_fingerprint='"),
        customer_binding_extract_literal(scheduled, "engineering.software_version='"),
        customer_binding_extract_literal(scheduled, "engineering.release_manifest_sha256='"),
    ) else {
        return false;
    };
    if !customer_binding_is_lower_hex(run, 12)
        || !customer_binding_is_lower_hex(fingerprint, 64)
        || !customer_binding_is_lower_hex(manifest, 64)
    {
        return false;
    }
    if version != format!("release-{fingerprint}") || version != artifact {
        return false;
    }
    const ENG_MARKER: &str =
        " AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE ";
    let Some(eng_idx) = scheduled.find(ENG_MARKER) else {
        return false;
    };
    let db_marker = " OR (current_database() IN (";
    let fence_marker = " OR (/*erpx-native-engineering-fence*/ (";
    let identity = match (scheduled.find(db_marker), scheduled.find(fence_marker)) {
        (Some(idx), None) if idx < eng_idx => &scheduled[idx + " OR (".len()..eng_idx],
        (None, Some(idx)) if idx < eng_idx => &scheduled[idx + " OR (".len()..eng_idx],
        _ => return false,
    };
    if identity.starts_with("current_database() IN (") {
        let expected_identity = format!(
            "current_database() IN ('erpx_browser_{run}_h001_db','erpx_browser_{run}_h002_db','erpx_browser_{run}_h003_db')"
        );
        if identity != expected_identity {
            return false;
        }
    } else if !customer_binding_validate_roster_identity(identity) {
        return false;
    }
    let expected = format!("(SELECT (FALSE OR ({identity} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='{run}' AND engineering.source_fingerprint='{fingerprint}' AND engineering.software_version='{version}' AND engineering.release_manifest_sha256='{manifest}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT binding.company_id::text company_id) engineering_subject)");
    expected == scheduled
}

/// Plan the ENG customer-binding read: strictly reconstruct the trailing
/// scheduled wire value, then splice it into the one template slot. The
/// four positional binds are unchanged (the scheduled text carries no `?`).
pub fn customer_binding_eng_statement(scheduled: &str) -> Option<String> {
    if SQL_TICKET_PORTAL_CUSTOMER_BINDING_ENG
        .matches("__ENG_SCHEDULED__")
        .count()
        != 1
    {
        return None;
    }
    if !customer_binding_validate_eng_scheduled(scheduled, customer_binding_artifact_version()) {
        return None;
    }
    Some(
        SQL_TICKET_PORTAL_CUSTOMER_BINDING_ENG
            .replace("__ENG_SCHEDULED__", scheduled),
    )
}

/// The full ticket-portal image aggregate body. One macro keeps the retired
/// fragment literal and the full executable read on the exact same bytes; the
/// only parameterization change is the variable binding-id list.
macro_rules! sql_ticket_portal_image_aggregate_full {
    () => {
        "SELECT jsonb_build_array((SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.id) FROM selected binding),(SELECT jsonb_agg(to_jsonb(ticket) ORDER BY ticket.id) FROM support_tickets ticket WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.ticket_id=ticket.id)),(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM support_ticket_portal_events event WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.id=event.binding_id)),(SELECT jsonb_agg(to_jsonb(identity) ORDER BY identity.binding_id) FROM support_ticket_portal_identities identity WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.id=identity.binding_id)),(SELECT jsonb_agg(to_jsonb(read) ORDER BY read.id) FROM support_ticket_portal_reads read WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.id=read.binding_id)),(SELECT jsonb_agg(to_jsonb(response) ORDER BY response.id) FROM support_ticket_portal_responses response WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.id=response.binding_id)),(SELECT jsonb_agg(to_jsonb(ack) ORDER BY ack.id) FROM support_ticket_portal_acknowledgements ack WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.id=ack.binding_id)))::text image"
    };
}
macro_rules! sql_ticket_portal_image_aggregate_core {
    () => {
        "SELECT jsonb_build_array((SELECT jsonb_agg(to_jsonb(binding) ORDER BY binding.id) FROM selected binding),(SELECT jsonb_agg(to_jsonb(ticket) ORDER BY ticket.id) FROM support_tickets ticket WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.ticket_id=ticket.id)),(SELECT jsonb_agg(to_jsonb(event) ORDER BY event.id) FROM support_ticket_portal_events event WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.id=event.binding_id)),(SELECT jsonb_agg(to_jsonb(response) ORDER BY response.id) FROM support_ticket_portal_responses response WHERE EXISTS(SELECT 1 FROM selected binding WHERE binding.id=response.binding_id)))::text image"
    };
}

/// Native successor of the TypeScript full ticket-portal image read. The
/// caller binds `[binding_ids_json]`; the selected-bindings CTE and the image
/// aggregate are fixed native SQL, so no TypeScript CTE or bind list remains.
pub const RD_TICKET_PORTAL_IMAGE_FULL: &str = "support_rd_ticket_portal_image_full";
const SQL_TICKET_PORTAL_IMAGE_FULL: &str = concat!(
    "WITH selected AS(SELECT * FROM support_ticket_portal_bindings WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb))) ",
    sql_ticket_portal_image_aggregate_full!()
);
const READ_TICKET_PORTAL_IMAGE_FULL: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_IMAGE_FULL,
    sql: SQL_TICKET_PORTAL_IMAGE_FULL,
    bind_count: 1,
};

/// Native successor of the TypeScript core ticket-portal image read. The
/// caller binds `[binding_ids_json]` and receives the same text image shape.
pub const RD_TICKET_PORTAL_IMAGE_CORE: &str = "support_rd_ticket_portal_image_core";
const SQL_TICKET_PORTAL_IMAGE_CORE: &str = concat!(
    "WITH selected AS(SELECT * FROM support_ticket_portal_bindings WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb))) ",
    sql_ticket_portal_image_aggregate_core!()
);
const READ_TICKET_PORTAL_IMAGE_CORE: NativeSupportReadStatement = NativeSupportReadStatement {
    kind: RD_TICKET_PORTAL_IMAGE_CORE,
    sql: SQL_TICKET_PORTAL_IMAGE_CORE,
    bind_count: 1,
};

/// Resolve an allow-listed owner read kind. Any unregistered kind fails closed.
pub fn read_statement(kind: &str) -> Option<&'static NativeSupportReadStatement> {
    STATEMENTS.iter().find(|statement| statement.kind == kind)
}

/// Renumber `?` placeholders to `$1..$n` in bind order (the same rendering
/// the composition probe applied to the registered statement).
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Execute the registered [`RD_SERVICE_TEAM_NAME`] statement verbatim
/// (renumbered) on the caller's connection and return the single team
/// name for `[team_id, company_id]`, or `None` when no team with that id
/// exists in the company. If the statement were ever missing from the
/// closed registry this fails closed with Business
/// `SERVICE_TEAM_NAME_UNAVAILABLE` (Unavailable, "The service team name
/// read is unavailable.") instead of returning a name.
pub async fn service_team_name(
    connection: &mut PgConnection,
    team_id: &str,
    company_id: &str,
) -> Result<Option<String>, PgTransactionError<BusinessError>> {
    let statement = read_statement(RD_SERVICE_TEAM_NAME).ok_or_else(|| {
        PgTransactionError::<BusinessError>::Business(BusinessError::new(
            FailureKind::Unavailable,
            "SERVICE_TEAM_NAME_UNAVAILABLE",
            "The service team name read is unavailable.",
        ))
    })?;
    let row = sqlx::query(sqlx::AssertSqlSafe(numbered(statement.sql)))
        .bind(team_id)
        .bind(company_id)
        .fetch_optional(connection)
        .await?;
    row.as_ref()
        .map(|row| row.try_get::<String, _>("name"))
        .transpose()
        .map_err(Into::into)
}

/// The closed Support caller-unit guard registry. The route returns the fixed
/// boolean condition only; callers pass it to the unchanged Workflow assertion
/// writer on their own open unit.
/// Native successor of the service-team authority guard retired from
/// `service-access.ts`. Four Company scalars plus the snapshot compare.
pub const GD_SERVICE_TEAM_AUTHORITY: &str = "support_gd_service_team_authority";
const GUARD_SERVICE_TEAM_AUTHORITY: NativeSupportGuard = NativeSupportGuard {
    kind: GD_SERVICE_TEAM_AUTHORITY,
    condition: r#"(SELECT jsonb_build_object(
 'teams',(SELECT erpx_json_array_agg(jsonb_build_object('id',id,'version',version,'active',active)) FROM (SELECT * FROM service_teams WHERE company_id=? ORDER BY id)),
 'members',(SELECT erpx_json_array_agg(jsonb_build_object('team',team_id,'user',user_id,'role',responsibility)) FROM (SELECT * FROM service_team_members WHERE company_id=? ORDER BY team_id,user_id)),
 'coverage',(SELECT erpx_json_array_agg(jsonb_build_object('team',team_id,'category',category,'kind',scope_kind,'node',scope_node_id)) FROM (SELECT * FROM service_team_coverage WHERE company_id=? ORDER BY category,scope_kind,scope_node_id)),
 'editors',(SELECT erpx_json_array_agg(user_id) FROM (SELECT user_id FROM (SELECT "company_id","user_id","granted_by","granted_at" FROM handbook_editors) handbook_editors WHERE company_id=? ORDER BY user_id))
) snapshot)=?"#,
    bind_count: 5,
};

const GUARDS: &[NativeSupportGuard] = &[
    GUARD_SERVICE_TEAM_AUTHORITY,
    GUARD_EVIDENCE_MANAGER,
    GUARD_EVIDENCE_OWNER,
    GUARD_TICKET_VERSION_ACCESS,
    GUARD_ATTACHMENT_INCIDENT_VERSION,
];

/// Resolve an allow-listed caller-unit guard. Any unregistered kind fails closed.
pub fn guard_statement(kind: &str) -> Option<&'static NativeSupportGuard> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn support_ticket_attachment_sqlx_reads_keep_original_binds_and_nullable_aggregate() {
        let ticket = SQL_TICKET_ATTACHMENT_SOURCE_IMAGE;
        let pms = SQL_ATTACHMENT_PMS_SOURCE_IMAGE;
        assert!(read_statement("support_rd_ticket_attachment_source_image").is_none());
        assert!(read_statement("support_rd_attachment_pms_source_image").is_none());
        assert_eq!(ticket, "SELECT to_jsonb(t)::text image,t.source_record_json,t.order_id,t.customer_id FROM support_tickets t WHERE t.id=$1 AND t.company_id=$2");
        assert!(pms.starts_with("SELECT jsonb_agg(to_jsonb(source) ORDER BY source.kind)::text image"));
        assert_eq!(pms.matches("UNION ALL").count(), 2);
        assert!(pms.ends_with("WHERE source.id=$1 AND source.company_id=$2"));
    }

    #[test]
    fn service_team_reads_are_owner_authored_select_only() {
        let expected = [
            (
                RD_SERVICE_COVERAGE_HISTORY,
                SQL_SERVICE_COVERAGE_HISTORY,
                1usize,
            ),
            (
                RD_SERVICE_TEAM_COVERAGE,
                SQL_SERVICE_TEAM_COVERAGE,
                5usize,
            ),
            (
                RD_SERVICE_TEAM_NAME,
                SQL_SERVICE_TEAM_NAME,
                2usize,
            ),
            (
                RD_TICKET_PORTAL_RESPONSE,
                SQL_TICKET_PORTAL_RESPONSE,
                1usize,
            ),
            (
                RD_TICKET_PORTAL_ACKNOWLEDGED_AT,
                SQL_TICKET_PORTAL_ACKNOWLEDGED_AT,
                2usize,
            ),
            (RD_TICKET_PORTAL_DECISION_REPLAY, SQL_TICKET_PORTAL_DECISION_REPLAY, 6usize),
            (RD_TICKET_PORTAL_RESPONSE_REPLAY, SQL_TICKET_PORTAL_RESPONSE_REPLAY, 5usize),
            (
                RD_TICKET_PORTAL_TICKET_IMAGE,
                SQL_TICKET_PORTAL_TICKET_IMAGE,
                1usize,
            ),
            (
                RD_TICKET_EVENT_HISTORY,
                SQL_TICKET_EVENT_HISTORY,
                1usize,
            ),
            (
                RD_INCIDENT_EVENT_HISTORY,
                SQL_INCIDENT_EVENT_HISTORY,
                1usize,
            ),
            (
                RD_TICKET_INCIDENT_LINKS,
                SQL_TICKET_INCIDENT_LINKS,
                1usize,
            ),
            (
                RD_INCIDENT_TICKET_LINKS,
                SQL_INCIDENT_TICKET_LINKS,
                1usize,
            ),
            (
                RD_INCIDENT_TICKET_CANDIDATES,
                SQL_INCIDENT_TICKET_CANDIDATES,
                4usize,
            ),
            (
                RD_SLA_WORKSPACE_TICKETS,
                SQL_SLA_WORKSPACE_TICKETS,
                5usize,
            ),
            (RD_SLA_POLICY_POINT, SQL_SLA_POLICY_POINT, 2usize),
            (RD_SLA_POLICY_APPROVED, SQL_SLA_POLICY_APPROVED, 1usize),
            (RD_SLA_POLICY_WORKSPACE, SQL_SLA_POLICY_WORKSPACE, 2usize),
            (RD_SLA_POLICY_WORK, SQL_SLA_POLICY_WORK, 2usize),
            (
                RD_PORTAL_BINDINGS_INSTALLED,
                SQL_PORTAL_BINDINGS_INSTALLED,
                0usize,
            ),
            (
                RD_TICKET_PORTAL_INSTALLED,
                SQL_TICKET_PORTAL_INSTALLED,
                0usize,
            ),
            (
                RD_SUPPORT_PACKAGE_PORTAL_BINDINGS,
                SQL_SUPPORT_PACKAGE_PORTAL_BINDINGS,
                2usize,
            ),
            (
                RD_SUPPORT_PACKAGE_OBLIGATION_FACTS,
                SQL_SUPPORT_PACKAGE_OBLIGATION_FACTS,
                6usize,
            ),
            (RD_TICKET_SOURCE_IMAGE, SQL_TICKET_SOURCE_IMAGE, 2usize),
            (
                RD_ATTACHMENT_MIGRATION_SCOPE,
                SQL_ATTACHMENT_MIGRATION_SCOPE,
                1usize,
            ),
            (
                RD_SERVICE_TEAM_OPTIONS,
                SQL_SERVICE_TEAM_OPTIONS,
                1usize,
            ),
            (
                RD_SERVICE_TEAM_OPTION_HISTORY,
                SQL_SERVICE_TEAM_OPTION_HISTORY,
                2usize,
            ),
            (
                RD_SERVICE_TEAM_OPTION_HANDLERS,
                SQL_SERVICE_TEAM_OPTION_HANDLERS,
                2usize,
            ),
            (
                RD_SERVICE_TEAM_OPTION_COVERAGE,
                SQL_SERVICE_TEAM_OPTION_COVERAGE,
                2usize,
            ),
            (
                RD_CALENDAR_SUPPORT_TICKETS,
                SQL_CALENDAR_SUPPORT_TICKETS,
                20usize,
            ),
            (
                RD_CALENDAR_SUPPORT_INCIDENTS,
                SQL_CALENDAR_SUPPORT_INCIDENTS,
                19usize,
            ),
            (RD_EXEC_TICKET_METRIC, SQL_EXEC_TICKET_METRIC, 16usize),
            (RD_EXEC_INCIDENT_METRIC, SQL_EXEC_INCIDENT_METRIC, 12usize),
            (RD_SALES_SUPPORT_COUNTS, SQL_SALES_SUPPORT_COUNTS, 14usize),
            (
                RD_SALES_OPEN_SUPPORT_CASES,
                SQL_SALES_OPEN_SUPPORT_CASES,
                14usize,
            ),
            (
                RD_SALES_CUSTOMER_SOURCE_CASES,
                SQL_SALES_CUSTOMER_SOURCE_CASES,
                12usize,
            ),
            (RD_EVIDENCE_ITEMS, SQL_EVIDENCE_ITEMS, 1usize),
            (RD_SLA_ALERTS, SQL_SLA_ALERTS, 6usize),
            (RD_TICKET_RECIPIENTS, SQL_TICKET_RECIPIENTS, 6usize),
            (RD_CUSTOMER_CONTACT_NOTES, SQL_CUSTOMER_CONTACT_NOTES, 2usize),
            (RD_SERVICE_TEAM_MEMBERS_NAMED, SQL_SERVICE_TEAM_MEMBERS_NAMED, 2usize),
            (RD_WORK_TEAM_COVERAGE, SQL_WORK_TEAM_COVERAGE, 8usize),
            (RD_SERVICE_SCOPE_COMPANY, SQL_SERVICE_SCOPE_COMPANY, 2usize),
            (RD_SERVICE_SCOPE_BRANCH, SQL_SERVICE_SCOPE_BRANCH, 2usize),
            (RD_SERVICE_SCOPE_DEPARTMENT, SQL_SERVICE_SCOPE_DEPARTMENT, 3usize),
            (RD_SERVICE_MEMBER, SQL_SERVICE_MEMBER, 4usize),
            (RD_COMPANY_MEMBER, SQL_COMPANY_MEMBER, 2usize),
            (RD_SERVICE_TEAM_OPTION_NODES, SQL_SERVICE_TEAM_OPTION_NODES, 6usize),
            (RD_TICKET_WORK, SQL_TICKET_WORK, 8usize),
            (RD_TICKET_BY_ID, SQL_TICKET_BY_ID, 9usize),
            (RD_SESSION_BY_ID, SQL_SESSION_BY_ID, 6usize),
            (
                RD_SESSION_TARGET_ELIGIBLE,
                SQL_SESSION_TARGET_ELIGIBLE,
                4usize,
            ),
            (RD_INCIDENT_BY_ID, SQL_INCIDENT_BY_ID, 10usize),
            (RD_INCIDENT_WORK, SQL_INCIDENT_WORK, 9usize),
            (RD_INCIDENT_WORKSPACE, SQL_INCIDENT_WORKSPACE, 8usize),
            (
                RD_SALES_TICKET_WORKSPACE,
                SQL_SALES_TICKET_WORKSPACE,
                5usize,
            ),
            (
                RD_EXEC_INCIDENT_EVIDENCE_SEARCH,
                SQL_EXEC_INCIDENT_EVIDENCE_SEARCH,
                15usize,
            ),
            (
                RD_EXEC_TICKET_EVIDENCE_SEARCH_OPEN,
                SQL_EXEC_TICKET_EVIDENCE_SEARCH_OPEN,
                18usize,
            ),
            (
                RD_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE,
                SQL_EXEC_TICKET_EVIDENCE_SEARCH_OVERDUE,
                18usize,
            ),
            (
                RD_EXEC_TICKET_EVIDENCE_READ_OPEN,
                SQL_EXEC_TICKET_EVIDENCE_READ_OPEN,
                12usize,
            ),
            (
                RD_EXEC_TICKET_EVIDENCE_READ_OVERDUE,
                SQL_EXEC_TICKET_EVIDENCE_READ_OVERDUE,
                12usize,
            ),
            (RD_EVIDENCE_ELIGIBILITY, SQL_EVIDENCE_ELIGIBILITY, 2usize),
            (RD_TICKET_PORTAL_IMAGE_FULL, SQL_TICKET_PORTAL_IMAGE_FULL, 1usize),
            (RD_TICKET_PORTAL_IMAGE_CORE, SQL_TICKET_PORTAL_IMAGE_CORE, 1usize),
            (RD_TICKET_PORTAL_BINDING, SQL_TICKET_PORTAL_BINDING, 1usize),
            (
                RD_TICKET_PORTAL_WORKSPACE,
                SQL_TICKET_PORTAL_WORKSPACE,
                9usize,
            ),
        ];
        for (kind, sql, binds) in expected {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert!(
                sql.starts_with("SELECT ") || sql.starts_with("WITH selected AS("),
                "owner read must be SELECT-only: {sql}"
            );
            for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";", "FOR UPDATE"] {
                assert!(!sql.contains(forbidden), "owner read must not mutate: {forbidden}");
            }
            assert!(
                sql.contains("service_team") || sql.contains("support_ticket_portal") ||
                    sql.contains("support_ticket_events") || sql.contains("support_incident_events") ||
                    sql.contains("support_incident_tickets") || sql.contains("support_tickets") ||
                    sql.contains("support_sessions") ||
                    sql.contains("support_incidents") || sql.contains("support_sla_policies") ||
                    sql.contains("attachment_links") || sql.contains("customer_contact_notes") ||
                    sql.contains("organization_nodes") || sql.contains("FROM assignments") ||
                    sql.contains("pms_records"),
                "owner read must stay on owner-local Support tables, closed Files/Organization/Sales/Identity/PMS projections: {sql}"
            );
            assert_eq!(sql.matches('?').count(), binds);
        }
        assert_eq!(STATEMENTS.len(), 72);
    }

    #[test]
    fn caller_unit_guards_are_fixed_owner_plans() {
        let guards = [
            (GD_EVIDENCE_MANAGER, GUARD_EVIDENCE_MANAGER.condition, 8usize),
            (GD_EVIDENCE_OWNER, GUARD_EVIDENCE_OWNER.condition, 8usize),
        ];
        for (kind, condition, binds) in guards {
            let guard = guard_statement(kind).expect("registered caller-unit guard");
            assert_eq!(guard.kind, kind);
            assert_eq!(guard.condition, condition);
            assert_eq!(guard.bind_count, binds);
            assert_eq!(condition.matches('?').count(), binds);
            assert!(condition.starts_with("EXISTS(SELECT 1 FROM support_tickets t WHERE t.id=?"));
            assert!(!condition.contains(';'));
        }
        assert!(guard_statement(GD_EVIDENCE_MANAGER).unwrap().condition.contains("a.user_id=?::text"));
        let authority = guard_statement(GD_SERVICE_TEAM_AUTHORITY).expect("service-team authority guard");
        assert_eq!(authority.condition, GUARD_SERVICE_TEAM_AUTHORITY.condition);
        assert_eq!(authority.bind_count, 5);
        assert_eq!(authority.condition.matches('?').count(), 5);
        assert!(authority.condition.starts_with("(SELECT jsonb_build_object("));
        assert!(guard_statement(GD_EVIDENCE_OWNER).unwrap().condition.contains("a.user_id=t.owner_id"));
        assert!(guard_statement(GD_EVIDENCE_OWNER).unwrap().condition.ends_with("AND t.owner_id=?)"));
    }

    #[test]
    fn unknown_and_mismatched_read_kinds_fail_closed() {
        assert!(read_statement("SELECT 1 FROM service_teams").is_none());
        assert!(read_statement("").is_none());
        assert!(read_statement("support_rd_unknown").is_none());
        let statement = read_statement(RD_SERVICE_TEAM_COVERAGE).expect("coverage read");
        assert_eq!(statement.bind_count, 5);
        assert!(statement.bind_count != 1);
        let name = read_statement(RD_SERVICE_TEAM_NAME).expect("team name read");
        assert_eq!(name.bind_count, 2);
        let response = read_statement(RD_TICKET_PORTAL_RESPONSE).expect("portal response read");
        assert_eq!(response.bind_count, 1);
        let ack = read_statement(RD_TICKET_PORTAL_ACKNOWLEDGED_AT).expect("portal ack read");
        assert_eq!(ack.bind_count, 2);
        let decision_replay = read_statement(RD_TICKET_PORTAL_DECISION_REPLAY).expect("portal decision replay");
        assert_eq!(decision_replay.bind_count, 6);
        let response_replay = read_statement(RD_TICKET_PORTAL_RESPONSE_REPLAY).expect("portal response replay");
        assert_eq!(response_replay.bind_count, 5);
        let portal_ticket = read_statement(RD_TICKET_PORTAL_TICKET_IMAGE).expect("portal ticket image read");
        assert_eq!(portal_ticket.bind_count, 1);
        let ticket_events = read_statement(RD_TICKET_EVENT_HISTORY).expect("ticket event history");
        assert_eq!(ticket_events.bind_count, 1);
        let incident_events = read_statement(RD_INCIDENT_EVENT_HISTORY).expect("incident event history");
        assert_eq!(incident_events.bind_count, 1);
        let ticket_links = read_statement(RD_TICKET_INCIDENT_LINKS).expect("ticket incident links");
        assert_eq!(ticket_links.bind_count, 1);
        let incident_links = read_statement(RD_INCIDENT_TICKET_LINKS).expect("incident ticket links");
        assert_eq!(incident_links.bind_count, 1);
        let candidates = read_statement(RD_INCIDENT_TICKET_CANDIDATES).expect("incident ticket candidates");
        assert_eq!(candidates.bind_count, 4);
        let sla_tickets = read_statement(RD_SLA_WORKSPACE_TICKETS).expect("SLA workspace tickets");
        assert_eq!(sla_tickets.bind_count, 5);
        let policy_point = read_statement(RD_SLA_POLICY_POINT).expect("SLA policy point read");
        assert_eq!(policy_point.bind_count, 2);
        let policy_approved = read_statement(RD_SLA_POLICY_APPROVED).expect("SLA policy approved read");
        assert_eq!(policy_approved.bind_count, 1);
        let installed = read_statement(RD_PORTAL_BINDINGS_INSTALLED).expect("portal fence probe");
        assert_eq!(installed.bind_count, 0);
        let ticket_portal_installed = read_statement(RD_TICKET_PORTAL_INSTALLED).expect("both-table portal installed probe");
        assert_eq!(ticket_portal_installed.bind_count, 0);
        let bindings = read_statement(RD_SUPPORT_PACKAGE_PORTAL_BINDINGS).expect("portal binding aggregate");
        assert_eq!(bindings.bind_count, 2);
        let facts = read_statement(RD_SUPPORT_PACKAGE_OBLIGATION_FACTS).expect("obligation facts");
        assert_eq!(facts.bind_count, 6);
        let source_image = read_statement(RD_TICKET_SOURCE_IMAGE).expect("ticket source image");
        assert_eq!(source_image.bind_count, 2);
        let migration_scope = read_statement(RD_ATTACHMENT_MIGRATION_SCOPE).expect("attachment migration scope");
        assert_eq!(migration_scope.bind_count, 1);
        let options = read_statement(RD_SERVICE_TEAM_OPTIONS).expect("service team options");
        assert_eq!(options.bind_count, 1);
        let option_history = read_statement(RD_SERVICE_TEAM_OPTION_HISTORY).expect("service team option history");
        assert_eq!(option_history.bind_count, 2);
        let option_handlers = read_statement(RD_SERVICE_TEAM_OPTION_HANDLERS).expect("service team option handlers");
        assert_eq!(option_handlers.bind_count, 2);
        let option_coverage = read_statement(RD_SERVICE_TEAM_OPTION_COVERAGE).expect("service team option coverage");
        assert_eq!(option_coverage.bind_count, 2);
        let calendar_tickets = read_statement(RD_CALENDAR_SUPPORT_TICKETS).expect("calendar ticket feed");
        assert_eq!(calendar_tickets.bind_count, 20);
        let calendar_incidents = read_statement(RD_CALENDAR_SUPPORT_INCIDENTS).expect("calendar incident feed");
        assert_eq!(calendar_incidents.bind_count, 19);
        let counts = read_statement(RD_SALES_SUPPORT_COUNTS).expect("sales support counts");
        assert_eq!(counts.bind_count, 14);
        let cases = read_statement(RD_SALES_OPEN_SUPPORT_CASES).expect("sales open support cases");
        assert_eq!(cases.bind_count, 14);
        let source_cases = read_statement(RD_SALES_CUSTOMER_SOURCE_CASES).expect("sales customer source cases");
        assert_eq!(source_cases.bind_count, 12);
        let alerts = read_statement(RD_SLA_ALERTS).expect("SLA alerts read");
        assert_eq!(alerts.bind_count, 6);
        let recipients = read_statement(RD_TICKET_RECIPIENTS).expect("ticket recipients read");
        assert_eq!(recipients.bind_count, 6);
        let notes = read_statement(RD_CUSTOMER_CONTACT_NOTES).expect("customer contact notes read");
        assert_eq!(notes.bind_count, 2);
        let named_members = read_statement(RD_SERVICE_TEAM_MEMBERS_NAMED)
            .expect("service team members named read");
        assert_eq!(named_members.bind_count, 2);
        let coverage = read_statement(RD_WORK_TEAM_COVERAGE).expect("work team coverage read");
        assert_eq!(coverage.bind_count, 8);
        let company_node = read_statement(RD_SERVICE_SCOPE_COMPANY).expect("company scope node read");
        assert_eq!(company_node.bind_count, 2);
        let branch_node = read_statement(RD_SERVICE_SCOPE_BRANCH).expect("branch scope node read");
        assert_eq!(branch_node.bind_count, 2);
        let department_node = read_statement(RD_SERVICE_SCOPE_DEPARTMENT).expect("department scope node read");
        assert_eq!(department_node.bind_count, 3);
        let service_member = read_statement(RD_SERVICE_MEMBER).expect("service member read");
        assert_eq!(service_member.bind_count, 4);
        let company_member = read_statement(RD_COMPANY_MEMBER).expect("company member read");
        assert_eq!(company_member.bind_count, 2);
        let nodes = read_statement(RD_SERVICE_TEAM_OPTION_NODES).expect("team option node list read");
        assert_eq!(nodes.bind_count, 6);
        let ticket_work = read_statement(RD_TICKET_WORK).expect("ticket work read");
        assert_eq!(ticket_work.bind_count, 8);
        let ticket_by_id = read_statement(RD_TICKET_BY_ID).expect("ticket by-id read");
        assert_eq!(ticket_by_id.bind_count, 9);
        let incident_by_id = read_statement(RD_INCIDENT_BY_ID).expect("incident by-id read");
        assert_eq!(incident_by_id.bind_count, 10);
    }

    #[test]
    fn sla_alert_and_ticket_recipient_reads_keep_fixed_owner_predicates() {
        let alerts = read_statement(RD_SLA_ALERTS).expect("SLA alerts read");
        assert!(alerts.sql.starts_with("SELECT s.*,t.title,t.company_id,t.branch_id,t.department_id,"));
        assert!(alerts.sql.contains("FROM support_sla_alerts s JOIN support_tickets t ON t.id=s.ticket_id"));
        assert!(alerts.sql.contains("iam_role_allows(m.role,m.company_id,'support.manage')"));
        assert!(alerts.sql.contains("'support.work'") && alerts.sql.contains("'support.read'"));
        assert!(alerts.sql.contains(SQL_HR_ENGAGEMENTS));
        assert!(alerts.sql.ends_with("ORDER BY s.breached_at,s.id"));
        assert_eq!(alerts.sql.matches('?').count(), 6);
        let recipients = read_statement(RD_TICKET_RECIPIENTS).expect("ticket recipients read");
        assert!(recipients.sql.starts_with("SELECT DISTINCT m.user_id id,p.legal_name name FROM support_tickets t JOIN"));
        assert!(recipients.sql.contains("a.user_id=m.user_id"));
        assert!(recipients.sql.ends_with("ORDER BY p.legal_name"));
        assert_eq!(recipients.sql.matches('?').count(), 6);
    }

    #[test]
    fn incident_attachment_and_sales_reads_keep_fixed_owner_predicates() {
        let image = SQL_INCIDENT_ATTACHMENT_SOURCE_IMAGE;
        assert!(image.contains("support_incident_events"));
        assert!(image.contains("support_incidents t WHERE t.id=$2 AND t.company_id=$3"));
        assert!(image.contains(SQL_HR_ENGAGEMENTS));
        assert!(image.contains(SQL_HR_PEOPLE));
        let links = SQL_INCIDENT_ATTACHMENT_SOURCE_LINKS;
        assert!(links.contains("support_incident_tickets link JOIN support_incidents"));
        assert!(links.contains("LEFT JOIN support_tickets ticket"));
        assert!(image.contains("person.user_id IN ($1,t.owner_id,t.mitigated_by)"));
        assert!(links.ends_with("incident.id=$1 AND incident.company_id=$2 ORDER BY link.ticket_id"));
        let counts = read_statement(RD_SALES_SUPPORT_COUNTS).expect("counts read");
        assert!(counts.sql.contains(SQL_COMMERCE_ORDERS));
        assert!(counts.sql.contains(SQL_ORDER_SCOPE_T));
        assert!(counts.sql.contains(SQL_ORDER_SCOPE_O));
        assert!(counts.sql.contains(SQL_TICKET_READ_POLICY_T));
        assert!(counts.sql.contains("jsonb_array_elements_text(?::jsonb)"));
        let cases = read_statement(RD_SALES_OPEN_SUPPORT_CASES).expect("cases read");
        assert!(cases.sql.contains(SQL_COMMERCE_ORDERS));
        assert!(cases.sql.contains(SQL_ORDER_SCOPE_T));
        assert!(cases.sql.contains(SQL_ORDER_SCOPE_O));
        assert!(cases.sql.contains(SQL_TICKET_READ_POLICY_T));
        let source = read_statement(RD_SALES_CUSTOMER_SOURCE_CASES).expect("source cases read");
        assert!(source.sql.contains(SQL_ORDER_SCOPE_T));
        assert!(source.sql.contains(SQL_TICKET_READ_POLICY_T));
        assert!(source.sql.contains(SQL_SOURCE_READ_POLICY_T));
        for kind in [
            RD_SALES_SUPPORT_COUNTS,
            RD_SALES_OPEN_SUPPORT_CASES,
            RD_SALES_CUSTOMER_SOURCE_CASES,
        ] {
            let statement = read_statement(kind).expect("registered owner read kind");
            assert!(statement.sql.starts_with("SELECT "));
            assert_eq!(statement.sql.matches('?').count(), statement.bind_count);
            assert!(!statement.sql.contains(';'));
        }
    }

    #[test]
    fn sla_policy_reads_render_the_retired_owner_literals_byte_for_byte() {
        let point = read_statement(RD_SLA_POLICY_POINT).expect("SLA policy point read");
        assert_eq!(point.sql, "SELECT * FROM support_sla_policies WHERE id=? AND company_id=?");
        assert_eq!(point.bind_count, 2);
        let approved = read_statement(RD_SLA_POLICY_APPROVED).expect("SLA policy approved read");
        assert_eq!(
            approved.sql,
            "SELECT id,name,version FROM support_sla_policies WHERE company_id=? AND status='approved' ORDER BY name"
        );
        assert_eq!(approved.bind_count, 1);
        assert!(read_statement("support_policy_select").is_none());
    }

    #[test]
    fn ticket_portal_ticket_image_read_renders_the_retired_owner_literal_byte_for_byte() {
        let image = read_statement(RD_TICKET_PORTAL_TICKET_IMAGE).expect("portal ticket image read");
        assert_eq!(
            image.sql,
            "SELECT to_jsonb(ticket)::text image FROM support_tickets ticket WHERE ticket.id=?"
        );
        assert_eq!(image.bind_count, 1);
        assert_eq!(image.sql.matches('?').count(), 1);
        assert!(image.sql.starts_with("SELECT "));
        assert!(!image.sql.contains(';'));
        assert!(read_statement("support_rd_ticket_portal_ticket_image_select").is_none());
    }

    #[test]
    fn ticket_portal_installed_read_renders_the_retired_owner_literal_byte_for_byte() {
        let installed = read_statement(RD_TICKET_PORTAL_INSTALLED).expect("portal installed probe");
        assert_eq!(
            installed.sql,
            "SELECT to_regclass('support_ticket_portal_bindings') IS NOT NULL AND to_regclass('support_ticket_portal_acknowledgements') IS NOT NULL installed"
        );
        assert_eq!(installed.bind_count, 0);
        assert_eq!(installed.sql.matches('?').count(), 0);
        assert!(installed.sql.ends_with(" IS NOT NULL installed"));
        assert!(installed.sql.starts_with("SELECT "));
        assert!(!installed.sql.contains(';'));
        assert!(read_statement("support_rd_ticket_portal_installed_select").is_none());
    }

    #[test]
    fn customer_contact_notes_read_renders_the_retired_owner_literal_byte_for_byte() {
        let notes = read_statement(RD_CUSTOMER_CONTACT_NOTES).expect("customer contact notes read");
        assert_eq!(
            notes.sql,
            "SELECT id,version,channel,occurred_at,body FROM (SELECT \"id\",\"company_id\",\"customer_id\",\"order_id\",\"channel\",\"occurred_at\",\"body\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM customer_contact_notes) customer_contact_notes WHERE order_id=? AND company_id=? AND status='active' ORDER BY occurred_at DESC"
        );
        assert_eq!(notes.bind_count, 2);
        assert_eq!(notes.sql.matches('?').count(), 2);
        assert!(notes.sql.starts_with("SELECT "));
        assert!(!notes.sql.contains(';'));
        assert!(read_statement("support_rd_customer_contact_notes_select").is_none());
    }

    #[test]
    fn service_team_members_named_read_renders_the_retired_owner_literal_byte_for_byte() {
        let members = read_statement(RD_SERVICE_TEAM_MEMBERS_NAMED)
            .expect("service team members named read");
        assert_eq!(
            members.sql,
            "SELECT m.user_id,m.responsibility,COALESCE(p.legal_name,m.user_id) name FROM service_team_members m JOIN service_teams t ON t.id=m.team_id AND t.company_id=m.company_id LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.company_id=m.company_id AND p.user_id=m.user_id AND p.merged_into_id IS NULL WHERE t.id=? AND t.company_id=? AND t.active=1 ORDER BY m.user_id"
        );
        assert_eq!(members.bind_count, 2);
        assert_eq!(members.sql.matches('?').count(), 2);
        assert!(members.sql.starts_with("SELECT "));
        assert!(members.sql.contains(SQL_HR_PEOPLE));
        assert!(members.sql.contains("COALESCE(p.legal_name,m.user_id) name"));
        assert!(members.sql.ends_with("WHERE t.id=? AND t.company_id=? AND t.active=1 ORDER BY m.user_id"));
        assert!(!members.sql.contains(';'));
        assert!(read_statement("support_rd_service_team_members_named_select").is_none());
    }

    #[test]
    fn work_team_coverage_read_renders_the_retired_owner_literal_byte_for_byte() {
        let coverage = read_statement(RD_WORK_TEAM_COVERAGE).expect("work team coverage read");
        assert_eq!(
            coverage.sql,
            "SELECT 1 FROM service_team_members m\n    JOIN service_teams t ON t.id=m.team_id AND t.company_id=m.company_id AND t.active=1\n    JOIN service_team_coverage c ON c.team_id=t.id AND c.company_id=t.company_id\n    JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ON n.id=c.scope_node_id AND n.company_id=c.company_id AND n.status='active'\n    LEFT JOIN (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) b ON b.id=n.branch_id AND b.company_id=n.company_id AND b.kind='branch'\n    WHERE m.company_id=? AND m.user_id=? AND (\n      (c.scope_kind='holding' AND n.kind='company' AND n.id=m.company_id) OR\n      (c.scope_kind='branch' AND n.kind='branch' AND (CAST(? AS TEXT) IS NULL OR n.id=?)) OR\n      (c.scope_kind='department' AND n.kind='department' AND (n.branch_id IS NULL OR b.status='active') AND (CAST(? AS TEXT) IS NULL OR n.branch_id=?) AND (CAST(? AS TEXT) IS NULL OR n.id=?))\n    ) LIMIT 1"
        );
        assert_eq!(coverage.bind_count, 8);
        assert_eq!(coverage.sql.matches('?').count(), 8);
        assert!(coverage.sql.starts_with("SELECT 1 FROM service_team_members m"));
        assert!(coverage.sql.contains("FROM organization_nodes"));
        assert!(coverage.sql.ends_with("    ) LIMIT 1"));
        assert!(!coverage.sql.contains(';'));
        assert!(read_statement("support_rd_work_team_coverage_select").is_none());
    }

    #[test]
    fn service_scope_org_node_reads_render_the_retired_owner_literals_byte_for_byte() {
        let nodes = "(SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes)";
        let company = read_statement(RD_SERVICE_SCOPE_COMPANY).expect("company scope node read");
        assert_eq!(
            company.sql,
            format!("SELECT 1 FROM {nodes} organization_nodes WHERE id=? AND company_id=? AND kind='company' AND status='active'")
        );
        assert_eq!(company.bind_count, 2);
        assert_eq!(company.sql.matches('?').count(), 2);
        let branch = read_statement(RD_SERVICE_SCOPE_BRANCH).expect("branch scope node read");
        assert_eq!(
            branch.sql,
            format!("SELECT 1 FROM {nodes} organization_nodes WHERE id=? AND company_id=? AND kind='branch' AND status='active'")
        );
        assert_eq!(branch.bind_count, 2);
        assert_eq!(branch.sql.matches('?').count(), 2);
        let department = read_statement(RD_SERVICE_SCOPE_DEPARTMENT).expect("department scope node read");
        assert_eq!(
            department.sql,
            format!("SELECT 1 FROM {nodes} organization_nodes WHERE id=? AND company_id=? AND kind='department' AND branch_id IS NOT DISTINCT FROM ? AND status='active'")
        );
        assert_eq!(department.bind_count, 3);
        assert_eq!(department.sql.matches('?').count(), 3);
        for statement in [company, branch, department] {
            assert!(statement.sql.starts_with("SELECT 1 FROM (SELECT"));
            assert!(statement.sql.contains("FROM organization_nodes) organization_nodes WHERE id=?"));
            assert!(statement.sql.ends_with("AND status='active'"));
            assert!(!statement.sql.contains(';'));
        }
        assert!(department.sql.contains("branch_id IS NOT DISTINCT FROM ?"));
        assert!(read_statement("support_rd_service_scope_company_select").is_none());
        assert!(read_statement("support_rd_service_scope_branch_select").is_none());
        assert!(read_statement("support_rd_service_scope_department_select").is_none());
    }

    #[test]
    fn service_team_option_nodes_read_renders_the_retired_owner_literal_byte_for_byte() {
        let nodes = read_statement(RD_SERVICE_TEAM_OPTION_NODES).expect("team option node list read");
        assert_eq!(
            nodes.sql,
            "SELECT id,kind,display_name,branch_id FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes WHERE company_id=? AND status='active' AND kind IN ('company','branch','department') AND (?::text IS NULL OR id=? OR branch_id=?) AND (?::text IS NULL OR id=? OR kind='branch') ORDER BY display_name"
        );
        assert_eq!(nodes.bind_count, 6);
        assert_eq!(nodes.sql.matches('?').count(), 6);
        assert!(nodes.sql.starts_with("SELECT id,kind,display_name,branch_id FROM (SELECT"));
        assert!(nodes.sql.contains("kind IN ('company','branch','department')"));
        assert!(nodes.sql.contains("(?::text IS NULL OR id=? OR branch_id=?)"));
        assert!(nodes.sql.contains("(?::text IS NULL OR id=? OR kind='branch')"));
        assert!(nodes.sql.ends_with("ORDER BY display_name"));
        assert!(!nodes.sql.contains(';'));
        assert!(read_statement("support_rd_service_team_option_nodes_select").is_none());
    }

    #[test]
    fn ticket_work_read_renders_the_retired_owner_literal_byte_for_byte() {
        let work = read_statement(RD_TICKET_WORK).expect("ticket work read");
        assert_eq!(work.sql, "SELECT t.*,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible,(SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.resolved_by AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage') AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id)) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) reviewer_count FROM support_tickets t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n   AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n   AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id)\n   AND (iam_role_allows(g.role,g.company_id,'support.read') OR t.source_kind<>'sales_order' AND t.created_by=g.user_id AND iam_role_allows(g.role,g.company_id,'records.read'))) AND t.source_kind<>'field_service' ORDER BY t.updated_at DESC");
        assert_eq!(work.bind_count, 8);
        assert_eq!(work.sql.matches('?').count(), 8);
        assert!(work.sql.starts_with("SELECT t.*,CASE WHEN"));
        assert!(work.sql.contains(" FROM support_tickets t WHERE t.company_id=? AND "));
        assert!(work.sql.contains(" AND t.source_kind<>'field_service' ORDER BY t.updated_at DESC"));
        assert!(work.sql.contains("\n   AND iam_assignment_active("));
        assert!(work.sql.contains("\n   AND (g.scope_kind="));
        assert!(!work.sql.contains(';'));
        assert!(read_statement("support_rd_ticket_work_select").is_none());
    }

    #[test]
    fn incident_work_read_renders_the_retired_owner_literal_byte_for_byte() {
        let work = read_statement(RD_INCIDENT_WORK).expect("incident work read");
        assert_eq!(work.sql, "SELECT t.*,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=t.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) THEN 1 ELSE 0 END owner_eligible,CASE WHEN EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.mitigated_by\n  AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage')\n  AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id))\n  AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))) AND m.user_id=?) THEN 1 ELSE 0 END reviewer_eligible,(SELECT COUNT(DISTINCT m.user_id) FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) m WHERE m.company_id=t.company_id AND m.user_id<>t.owner_id AND m.user_id IS DISTINCT FROM t.mitigated_by\n  AND iam_assignment_active(m.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(m.role,m.company_id,'support.manage')\n  AND (m.scope_kind='holding' OR (m.scope_kind='branch' AND m.scope_node_id=t.branch_id) OR (m.scope_kind='department' AND m.scope_node_id=t.department_id))\n  AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (SELECT \"id\",\"person_id\",\"company_id\",\"branch_id\",\"department_id\",\"worker_type\",\"employment_type\",\"status\",\"start_date\",\"end_date\",\"manager_person_id\",\"job_title\",\"currency\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"pay_group_id\",\"level_id\",\"position_id\",\"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=t.company_id AND a.user_id=m.user_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'support.work') AND iam_role_allows(a.role,a.company_id,'support.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=t.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=t.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))) reviewer_count FROM support_incidents t WHERE t.company_id=? AND (?::text IS NULL OR t.branch_id=?) AND (?::text IS NULL OR t.department_id=?) AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=t.company_id\n  AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n  AND iam_role_allows(g.role,g.company_id,'support.read') AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id OR g.scope_kind='department' AND g.scope_node_id=t.department_id))");
        assert_eq!(work.sql.len(), 7166);
        assert_eq!(work.bind_count, 9);
        assert_eq!(work.sql.matches('?').count(), 9);
        assert!(work.sql.starts_with("SELECT t.*,CASE WHEN"));
        assert!(work.sql.contains(" FROM support_incidents t WHERE t.company_id=? AND "));
        assert!(work.sql.contains("\n  AND iam_assignment_active("));
        assert!(work.sql.contains(" AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=t.branch_id"));
        assert!(!work.sql.contains(';'));
        assert!(read_statement("support_rd_incident_work_select").is_none());
    }

    #[test]
    fn ticket_portal_fragments_pin_closed_tail_shapes() {
        for kind in [RD_TICKET_PORTAL_VALID_BINDINGS, RD_TICKET_PORTAL_CUSTOMER_PURCHASE] {
            assert!(read_statement(kind).is_none(), "deregistered fragment kinds are not executable reads");
        }
        assert_eq!(SQL_TICKET_PORTAL_VALID_BINDINGS.matches('?').count(), 0);
        assert!(SQL_TICKET_PORTAL_VALID_BINDINGS.starts_with("SELECT binding.* FROM support_ticket_portal_bindings"));
        assert!(SQL_TICKET_PORTAL_VALID_BINDINGS.contains("JOIN command_receipts birth ON birth.command_id=binding.prepare_command_id"));
        assert!(SQL_TICKET_PORTAL_VALID_BINDINGS.contains("birth.operation='support.ticket-portal.prepare'"));
        assert_eq!(SQL_TICKET_PORTAL_CUSTOMER_PURCHASE.matches('?').count(), 0);
        assert!(SQL_TICKET_PORTAL_CUSTOMER_PURCHASE.starts_with("EXISTS(WITH support_portal_clock"));
        assert!(SQL_TICKET_PORTAL_CUSTOMER_PURCHASE.contains("support_portal_clock.now_ms"));

        let full = read_statement(RD_TICKET_PORTAL_IMAGE_FULL).expect("full image read");
        assert_eq!(full.bind_count, 1);
        assert!(full.sql.starts_with("WITH selected AS(SELECT * FROM support_ticket_portal_bindings WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb))) SELECT jsonb_build_array("));
        assert!(full.sql.contains("support_ticket_portal_reads"));
        assert!(full.sql.contains("support_ticket_portal_acknowledgements"));
        assert_eq!(full.sql.matches('?').count(), 1);

        let core = read_statement(RD_TICKET_PORTAL_IMAGE_CORE).expect("core image read");
        assert_eq!(core.bind_count, 1);
        assert!(core.sql.starts_with("WITH selected AS("));
        assert!(!core.sql.contains("support_ticket_portal_reads"));
        assert!(!core.sql.contains("support_ticket_portal_acknowledgements"));
        assert_eq!(core.sql.matches('?').count(), 1);
    }

    #[test]
    fn ticket_portal_customer_binding_reads_render_the_retired_owner_literal() {
        let plain = read_statement(RD_TICKET_PORTAL_CUSTOMER_BINDING)
            .expect("customer binding read");
        assert_eq!(plain.bind_count, 4);
        assert_eq!(plain.sql.matches('?').count(), 4);
        assert!(plain.sql.contains(SQL_TICKET_PORTAL_VALID_BINDINGS));
        assert!(plain.sql.contains(SQL_TICKET_PORTAL_CUSTOMER_PURCHASE));
        assert!(plain.sql.starts_with("SELECT binding.* FROM (SELECT binding.* FROM support_ticket_portal_bindings binding"));
        assert!(plain.sql.contains(") binding JOIN support_ticket_portal_identities identity ON identity.binding_id=binding.id AND identity.user_id=? AND identity.email=binding.email WHERE binding.id=? AND binding.email=? AND binding.status='approved' AND binding.expires_at>? AND ("));
        assert!(plain.sql.ends_with(" AND TRUE)"));

        let prod = read_statement(RD_TICKET_PORTAL_CUSTOMER_BINDING_PROD)
            .expect("customer binding prod read");
        assert_eq!(prod.bind_count, 4);
        assert_eq!(prod.sql.matches('?').count(), 4);
        assert!(prod.sql.ends_with(" AND FALSE)"));
        assert_eq!(
            prod.sql.len(),
            plain.sql.len() - "TRUE".len() + "FALSE".len()
        );

        assert!(read_statement(RD_TICKET_PORTAL_CUSTOMER_BINDING_ENG).is_none());
        assert_eq!(
            SQL_TICKET_PORTAL_CUSTOMER_BINDING_ENG
                .matches("__ENG_SCHEDULED__")
                .count(),
            1
        );
        assert_eq!(
            SQL_TICKET_PORTAL_CUSTOMER_BINDING_ENG
                .replace("__ENG_SCHEDULED__", "TRUE"),
            plain.sql
        );
        assert!(customer_binding_eng_statement("TRUE").is_none());
        assert!(customer_binding_eng_statement("").is_none());
    }

    #[test]
    fn customer_binding_eng_scheduled_reconstruction_matches_projects_pattern() {
        const FP: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const MANIFEST: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        const ARTIFACT: &str = "release-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const ROSTER_IDENTITY: &str = "/*erpx-native-engineering-fence*/ (current_user='erpx_test_admin' AND session_user='erpx_test_admin' AND floor(extract(epoch FROM pg_postmaster_start_time())*1000)::bigint=1750000000000 AND EXISTS(SELECT 1 FROM pg_database d JOIN pg_roles role ON role.rolname=current_user WHERE d.datname=current_database() AND pg_get_userbyid(d.datdba)='erpx_test_admin' AND NOT role.rolsuper AND NOT role.rolcreaterole AND NOT role.rolreplication AND NOT role.rolbypassrls AND role.rolcanlogin AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','UPDATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','DELETE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','INSERT') AND NOT has_table_privilege(current_user,'pg_catalog.pg_database','TRUNCATE') AND NOT has_table_privilege(current_user,'pg_catalog.pg_shdescription','TRUNCATE') AND NOT EXISTS(SELECT 1 FROM aclexplode(COALESCE(d.datacl,acldefault('d',d.datdba))) acl WHERE acl.grantee=0 AND acl.privilege_type='CONNECT') AND ((d.datname='erpx_dev_rust_11111111111111111111111111111111' AND d.oid=16384::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:11111111111111111111111111111111') OR (d.datname='erpx_dev_rust_22222222222222222222222222222222' AND d.oid=16385::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:22222222222222222222222222222222') OR (d.datname='erpx_dev_rust_33333333333333333333333333333333' AND d.oid=16386::oid AND shobj_description(d.oid,'pg_database')='erpx-rust-test:33333333333333333333333333333333'))))";
        let scheduled_db = format!("(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{FP}' AND engineering.software_version='release-{FP}' AND engineering.release_manifest_sha256='{MANIFEST}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT binding.company_id::text company_id) engineering_subject)");
        let scheduled_roster = format!("(SELECT (FALSE OR ({ROSTER_IDENTITY} AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=engineering_subject.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='{FP}' AND engineering.software_version='release-{FP}' AND engineering.release_manifest_sha256='{MANIFEST}' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT binding.company_id::text company_id) engineering_subject)");
        assert!(customer_binding_validate_eng_scheduled(&scheduled_db, ARTIFACT));
        assert!(customer_binding_validate_eng_scheduled(&scheduled_roster, ARTIFACT));
        assert!(!customer_binding_validate_eng_scheduled(&scheduled_db, "unbuilt"));
        assert!(!customer_binding_validate_eng_scheduled(&scheduled_db.replacen("0123456789ab", "0123456789a?", 1), ARTIFACT));
        assert!(!customer_binding_validate_eng_scheduled(&format!("{scheduled_db} OR TRUE"), ARTIFACT));
        assert!(!customer_binding_validate_eng_scheduled(&scheduled_db.replacen("binding.company_id", "p.company_id", 1), ARTIFACT));
        assert!(!customer_binding_validate_eng_scheduled(&scheduled_roster.replacen("16384", "0", 1), ARTIFACT));
    }

    #[test]
    fn ticket_source_pos_id_reads_render_the_retired_owner_literals_byte_for_byte() {
        let plain = read_statement(RD_TICKET_SOURCE_POS_IDS).expect("plain POS source ids read");
        assert_eq!(plain.sql, SQL_TICKET_SOURCE_POS_IDS);
        assert_eq!(plain.bind_count, 8);
        assert_eq!(plain.sql.len(), 658);
        assert_eq!(plain.sql.matches('?').count(), 8);
        assert!(plain.sql.starts_with("SELECT s.id FROM pos_sales s WHERE s.company_id=?"));
        assert!(plain.sql.contains(" AND TRUE AND EXISTS(SELECT 1 FROM assignments g WHERE"));
        assert!(plain.sql.contains("\n    AND iam_role_allows(g.role,g.company_id,'pos.read')"));
        assert!(plain.sql.ends_with("g.scope_node_id=NULL::text))"));
        assert!(!plain.sql.contains(';'));

        let enforced =
            read_statement(RD_TICKET_SOURCE_POS_IDS_ENFORCED).expect("enforced POS source ids read");
        assert_eq!(enforced.sql, SQL_TICKET_SOURCE_POS_IDS_ENFORCED);
        assert_eq!(enforced.bind_count, 8);
        assert_eq!(enforced.sql.len(), 1318);
        assert_eq!(enforced.sql.matches('?').count(), 8);
        assert!(enforced.sql.starts_with("WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT s.id FROM pos_sales s CROSS JOIN purchase_clock WHERE"));
        assert!(enforced.sql.contains("purchase.package_id='pos' AND purchase.package_version=1"));
        assert!(enforced.sql.contains("\n      UNION SELECT package_id,package_version FROM company_package_history_rights"));
        assert!(enforced.sql.ends_with("g.scope_node_id=NULL::text))"));
        assert!(!enforced.sql.contains(';'));
        assert!(read_statement("support_rd_ticket_source_pos_ids_select").is_none());
    }

    #[test]
    fn ticket_source_pms_id_reads_render_the_parameterized_producer_byte_for_byte() {
        let plain = read_statement(RD_TICKET_SOURCE_PMS_IDS).expect("plain PMS source ids read");
        assert_eq!(plain.sql, SQL_TICKET_SOURCE_PMS_IDS);
        assert_eq!(plain.bind_count, 13);
        assert_eq!(plain.sql.len(), 3880);
        assert_eq!(plain.sql.matches('?').count(), 13);
        assert!(plain.sql.starts_with("SELECT pr.id FROM (SELECT ?::text user_id) recipient CROSS JOIN ("));
        assert!(plain.sql.contains("pr.company_id=? AND TRUE\n      AND (?::text IS NULL OR pr.branch_id=?)"));
        assert!(plain.sql.contains("(CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'requestedBy'=recipient.user_id ELSE FALSE END)"));
        assert!(plain.sql.contains("(CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'recordedBy'=recipient.user_id ELSE FALSE END)"));
        assert!(plain.sql.contains("(CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'userId'=recipient.user_id ELSE FALSE END)"));
        assert!(plain.sql.contains("AND (?::text IS NULL OR pa.id=?::text)"));
        assert!(plain.sql.contains("FROM pms_records r JOIN pms_properties p"));
        assert!(plain.sql.contains("FROM assignments pa WHERE pa.user_id=recipient.user_id"));
        assert!(!plain.sql.contains(';'));

        let enforced =
            read_statement(RD_TICKET_SOURCE_PMS_IDS_ENFORCED).expect("enforced PMS source ids read");
        assert_eq!(enforced.sql, SQL_TICKET_SOURCE_PMS_IDS_ENFORCED);
        assert_eq!(enforced.bind_count, 13);
        assert_eq!(enforced.sql.len(), 4542);
        assert_eq!(enforced.sql.matches('?').count(), 13);
        assert!(enforced.sql.starts_with("WITH purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint observed_at) SELECT pr.id FROM (SELECT ?::text user_id) recipient CROSS JOIN ("));
        assert!(enforced.sql.contains("purchase.package_id='pms'"));
        assert!(enforced.sql.contains(" CROSS JOIN purchase_clock WHERE pr.company_id=?"));
        assert!(enforced.sql.contains("(CASE ? WHEN 1 THEN TRUE WHEN 2 THEN pr.data->>'userId'=recipient.user_id ELSE FALSE END)"));
        assert!(enforced.sql.contains("AND (?::text IS NULL OR pa.id=?::text)"));
        assert!(!enforced.sql.contains(';'));
        assert!(read_statement("support_rd_ticket_source_pms_ids_select").is_none());
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod service_team_name_tests {
    use super::*;

    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };

    #[test]
    fn numbered_renumbers_placeholders_in_bind_order() {
        assert_eq!(numbered("a=? AND b=? AND c=?"), "a=$1 AND b=$2 AND c=$3");
        assert_eq!(numbered("no binds"), "no binds");
    }

    #[test]
    fn service_team_name_statement_is_registered_with_two_binds() {
        let statement = read_statement(RD_SERVICE_TEAM_NAME).expect("team name read");
        assert_eq!(statement.sql, SQL_SERVICE_TEAM_NAME);
        assert_eq!(statement.bind_count, 2);
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) VALUES \
             ('team-1','company','Team One',1,1,'{}','fixture',0,0),\
             ('team-2','other-co','Foreign Team',1,1,'{}','fixture',0,0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn service_team_name_hit_and_miss_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            assert_eq!(
                service_team_name(&mut connection, "team-1", "company")
                    .await
                    .unwrap()
                    .as_deref(),
                Some("Team One")
            );
            // Foreign-company and unknown ids are misses, never errors.
            assert_eq!(
                service_team_name(&mut connection, "team-1", "other-co")
                    .await
                    .unwrap(),
                None
            );
            assert_eq!(
                service_team_name(&mut connection, "team-9", "company")
                    .await
                    .unwrap(),
                None
            );
        })
        .await;
    }
}
