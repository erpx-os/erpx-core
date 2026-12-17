//! Owner-owned caller-unit read and guard plans for Agent.
//!
//! Generated from the retired TypeScript owner-local fixed literals with the
//! exact positional payloads; the mounted `agent/read-plan` route resolves the
//! kind here and returns the statement for the caller to prepare and run on its
//! own already-open unit. Guards are complete conditions the caller hands to
//! the unchanged Workflow assertion writer; the plan executor also evaluates
//! each guard standalone as `SELECT (<guard>)` for the read-plan reply.
//!
//! Reads carry no receipt/audit/outbox ledger: the caller executes them on the
//! same unit as the surrounding command, so they observe uncommitted effects.
//! No SQL is ever accepted from the wire and no TypeScript SQL remains for
//! these kinds.

/// A planned owner read. `kind` is the allow-listed discriminator, `sql` the
/// exact statement the retired owner literal bound, `bind_count` the positional
/// argument count and `scope` the routing scope.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeReadStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub scope: &'static str,
}

/// Retired `policyCandidates` assignment projection. Binds
/// `[companyId, userId, userId]`; the pool-member witness keeps its own bind.
pub const AG_RD_POLICY_CANDIDATES: &str = "ag_rd_policy_candidates";
const SQL_POLICY_CANDIDATES: &str = "SELECT x.id,x.version assignment_version,x.scope_path,x.pool_id,x.agent_version_id,\n      v.version version_revision,v.prompt,v.allowed_sources_json,v.status version_status,\n      c.version catalog_version,c.status catalog_status,p.version pool_version,p.status pool_status\n     FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id\n     JOIN agent_catalog c ON c.id=v.agent_id LEFT JOIN agent_pools p ON p.id=x.pool_id\n     WHERE x.company_id=? AND c.company_id=x.company_id AND x.status='active'\n       AND (x.user_id=? OR EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=x.pool_id AND m.user_id=? AND m.revoked_at IS NULL))\n     ORDER BY length(x.scope_path) DESC,x.created_at DESC,x.id";
const READ_POLICY_CANDIDATES: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_POLICY_CANDIDATES,
    sql: SQL_POLICY_CANDIDATES,
    bind_count: 3,
    scope: "holding",
};

/// Retired `activePrivateSession` witness with the caller-supplied expiry bind.
pub const AG_RD_ACTIVE_PRIVATE_SESSION: &str = "ag_rd_active_private_session";
const SQL_ACTIVE_PRIVATE_SESSION: &str = "SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status='active' AND c.expires_at>?";
const READ_ACTIVE_PRIVATE_SESSION: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_ACTIVE_PRIVATE_SESSION,
    sql: SQL_ACTIVE_PRIVATE_SESSION,
    bind_count: 5,
    scope: "holding",
};

/// Retired `guardPrivateSession` caller-unit guard with the DB-clock expiry.
pub const AG_GUARD_PRIVATE_SESSION: &str = "ag_guard_private_session";
const SQL_GUARD_PRIVATE_SESSION: &str = "EXISTS(SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status='active' AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)";
const GUARD_PRIVATE_SESSION: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_PRIVATE_SESSION,
    sql: SQL_GUARD_PRIVATE_SESSION,
    bind_count: 4,
    scope: "holding",
};

/// Retired `guardDefaultPolicy` caller-unit guard. The `'?'` inside the path
/// prefix expression is a literal character from the retired SQL, not a bind;
/// the registry still fences exactly six positional values.
pub const AG_GUARD_DEFAULT_POLICY: &str = "ag_guard_default_policy";
const SQL_GUARD_DEFAULT_POLICY: &str = "NOT EXISTS(SELECT 1 FROM agent_assignments x WHERE x.company_id=? AND x.status='active'\n    AND (x.scope_path='/' OR ?=x.scope_path OR starts_with(?,x.scope_path||'/') OR starts_with(?,x.scope_path||'?'))\n    AND (x.user_id=? OR EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=x.pool_id AND m.user_id=? AND m.revoked_at IS NULL)))";
const GUARD_DEFAULT_POLICY: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_DEFAULT_POLICY,
    sql: SQL_GUARD_DEFAULT_POLICY,
    bind_count: 6,
    scope: "holding",
};

/// Retired `guardApprovedPolicy` caller-unit guard.
pub const AG_GUARD_APPROVED_POLICY: &str = "ag_guard_approved_policy";
const SQL_GUARD_APPROVED_POLICY: &str = "EXISTS(SELECT 1 FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id LEFT JOIN agent_pools p ON p.id=x.pool_id\n      WHERE x.id=? AND x.company_id=? AND c.company_id=x.company_id AND x.version=? AND x.status='active'\n      AND v.id=? AND v.version=? AND v.status='approved' AND c.version=? AND c.status='approved'\n      AND (x.user_id=? OR p.id=? AND p.status='active' AND p.version=? AND EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=p.id AND m.user_id=? AND m.revoked_at IS NULL)))";
const GUARD_APPROVED_POLICY: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_APPROVED_POLICY,
    sql: SQL_GUARD_APPROVED_POLICY,
    bind_count: 10,
    scope: "holding",
};

/// Retired `latestPrivateSession` generation read.
pub const AG_RD_LATEST_PRIVATE_SESSION: &str = "ag_rd_latest_private_session";
const SQL_LATEST_PRIVATE_SESSION: &str = "SELECT s.id,s.generation,c.status,c.expires_at FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.company_id=? AND s.user_id=? AND s.assignment_id=? AND s.scope_key=? AND s.conversation_key=? ORDER BY s.generation DESC LIMIT 1";
const READ_LATEST_PRIVATE_SESSION: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_LATEST_PRIVATE_SESSION,
    sql: SQL_LATEST_PRIVATE_SESSION,
    bind_count: 5,
    scope: "holding",
};

/// Retired `connection` provider read.
pub const AG_RD_AI_CONNECTION: &str = "ag_rd_ai_connection";
const SQL_AI_CONNECTION: &str =
    "SELECT * FROM ai_connections WHERE id=? AND company_id=? AND deleted_at IS NULL";
const READ_AI_CONNECTION: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_AI_CONNECTION,
    sql: SQL_AI_CONNECTION,
    bind_count: 2,
    scope: "holding",
};

/// Retired `revision` provider read.
pub const AG_RD_AI_CONNECTION_REVISION: &str = "ag_rd_ai_connection_revision";
const SQL_AI_CONNECTION_REVISION: &str =
    "SELECT * FROM ai_connection_revisions WHERE connection_id=? AND revision=?";
const READ_AI_CONNECTION_REVISION: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_AI_CONNECTION_REVISION,
    sql: SQL_AI_CONNECTION_REVISION,
    bind_count: 2,
    scope: "holding",
};

/// Retired `currentSelection` company-settings read.
pub const AG_RD_AI_COMPANY_SETTINGS: &str = "ag_rd_ai_company_settings";
const SQL_AI_COMPANY_SETTINGS: &str = "SELECT * FROM ai_company_settings WHERE company_id=?";
const READ_AI_COMPANY_SETTINGS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_AI_COMPANY_SETTINGS,
    sql: SQL_AI_COMPANY_SETTINGS,
    bind_count: 1,
    scope: "holding",
};

/// Retired collaboration home AI name read.
pub const AG_RD_HOME_AI_NAME: &str = "ag_rd_home_ai_name";
const SQL_HOME_AI_NAME: &str = "SELECT home_ai_name FROM ai_company_settings WHERE company_id=?";
const READ_HOME_AI_NAME: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_HOME_AI_NAME,
    sql: SQL_HOME_AI_NAME,
    bind_count: 1,
    scope: "holding",
};

/// Retired collaboration previous-name witness.
pub const AG_RD_HOME_NAME_HISTORY_EXISTS: &str = "ag_rd_home_name_history_exists";
const SQL_HOME_NAME_HISTORY_EXISTS: &str =
    "SELECT 1 FROM ai_home_name_history WHERE company_id=? AND name=?";
const READ_HOME_NAME_HISTORY_EXISTS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_HOME_NAME_HISTORY_EXISTS,
    sql: SQL_HOME_NAME_HISTORY_EXISTS,
    bind_count: 2,
    scope: "holding",
};

/// Retired `aiProviderOverview` connection list.
pub const AG_RD_AI_CONNECTIONS: &str = "ag_rd_ai_connections";
const SQL_AI_CONNECTIONS: &str =
    "SELECT * FROM ai_connections WHERE company_id=? AND deleted_at IS NULL ORDER BY created_at,id";
const READ_AI_CONNECTIONS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_AI_CONNECTIONS,
    sql: SQL_AI_CONNECTIONS,
    bind_count: 1,
    scope: "holding",
};

/// Retired `aiProviderOverview` thirty-day usage aggregate.
pub const AG_RD_AI_PROVIDER_USAGE: &str = "ag_rd_ai_provider_usage";
const SQL_AI_PROVIDER_USAGE: &str = "SELECT connection_id,model,COUNT(*) requests,SUM(input_tokens) input_tokens,SUM(output_tokens) output_tokens,SUM(CASE WHEN status='failed' THEN 1 ELSE 0 END) failures FROM ai_provider_usage WHERE company_id=? AND created_at>=? GROUP BY connection_id,model";
const READ_AI_PROVIDER_USAGE: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_AI_PROVIDER_USAGE,
    sql: SQL_AI_PROVIDER_USAGE,
    bind_count: 2,
    scope: "holding",
};

/// Retired AI gateway monthly policy read. Binds
/// `[start, end, start, end, start, end]`.
pub const AG_RD_AI_GATEWAY_POLICY: &str = "ag_rd_ai_gateway_policy";
const SQL_AI_GATEWAY_POLICY: &str = "SELECT p.platform_enabled,p.monthly_request_limit::bigint monthly_request_limit,p.monthly_spend_cap_satang,p.reservation_satang,p.updated_by,p.updated_at,\n    (SELECT count(*)::bigint FROM ai_gateway_requests r WHERE r.created_at>=? AND r.created_at<?) monthly_requests,\n    (SELECT coalesce(sum(coalesce(e.thb_satang,r.reservation_satang)),0)::bigint FROM ai_gateway_requests r\n      LEFT JOIN ai_provider_cost_evidence e ON e.request_id=r.id\n      WHERE r.funding_source='erpx' AND r.created_at>=? AND r.created_at<?) monthly_reserved_or_verified_satang,\n    (SELECT count(*)::bigint FROM ai_gateway_requests r LEFT JOIN ai_provider_cost_evidence e ON e.request_id=r.id\n      WHERE r.funding_source='erpx' AND r.status='succeeded' AND e.reconciled_at IS NULL\n        AND r.created_at>=? AND r.created_at<?) pending_platform_cost_requests\n    FROM ai_gateway_policies p WHERE p.singleton=1";
const READ_AI_GATEWAY_POLICY: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_AI_GATEWAY_POLICY,
    sql: SQL_AI_GATEWAY_POLICY,
    bind_count: 6,
    scope: "holding",
};

/// Retired Commercial AI usage projection. Binds
/// `[start, end, holdingId, branchId, branchId]`.
pub const AG_RD_COMMERCIAL_AI_USAGE: &str = "ag_rd_commercial_ai_usage";
const SQL_COMMERCIAL_AI_USAGE: &str = "SELECT COALESCE(g.id,a.id) id,COALESCE(g.company_id,a.company_id) company_id,\n        CASE WHEN g.id IS NOT NULL THEN g.branch_id ELSE a.branch_id END branch_id,COALESCE(g.model,a.model) model,\n        COALESCE(g.feature,a.feature) feature,a.status,\n        COALESCE(g.input_tokens,a.input_tokens,0) input_tokens,\n        COALESCE(g.output_tokens,a.output_tokens,0) output_tokens,\n        CASE WHEN g.id IS NULL THEN COALESCE(a.funding_source,'unknown')\n             WHEN a.id IS NULL THEN g.funding_source\n             WHEN a.branch_id IS DISTINCT FROM g.branch_id\n               OR a.model IS DISTINCT FROM g.model\n               OR a.feature IS DISTINCT FROM g.feature THEN 'unknown'\n             WHEN a.funding_source=g.funding_source THEN g.funding_source\n             ELSE 'unknown' END funding_source,\n        COALESCE(g.created_at,a.created_at) created_at,\n        g.status gateway_status,g.provider,g.model gateway_model,g.units_json::text units_json,\n        e.provider_statement_id,e.thb_satang verified_cost_satang,e.verified_at,e.reconciled_at\n      FROM ai_gateway_requests g\n      FULL OUTER JOIN ai_provider_usage a ON a.id=g.usage_id AND a.company_id=g.company_id\n      LEFT JOIN ai_provider_cost_evidence e ON e.request_id=g.id\n      WHERE COALESCE(g.created_at,a.created_at)>=? AND COALESCE(g.created_at,a.created_at)<?\n        AND (g.holding_id IS NULL OR g.holding_id=?)\n        AND (?::text IS NULL OR (CASE WHEN g.id IS NOT NULL THEN g.branch_id ELSE a.branch_id END)=?)\n      ORDER BY COALESCE(g.created_at,a.created_at) DESC,COALESCE(g.id,a.id) DESC";
const READ_COMMERCIAL_AI_USAGE: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_COMMERCIAL_AI_USAGE,
    sql: SQL_COMMERCIAL_AI_USAGE,
    bind_count: 5,
    scope: "holding",
};

/// Retired Commercial earliest AI usage read.
pub const AG_RD_COMMERCIAL_EARLIEST_AI_USAGE: &str = "ag_rd_commercial_earliest_ai_usage";
const SQL_COMMERCIAL_EARLIEST_AI_USAGE: &str =
    "SELECT MIN(created_at) earliest FROM ai_provider_usage";
const READ_COMMERCIAL_EARLIEST_AI_USAGE: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_COMMERCIAL_EARLIEST_AI_USAGE,
    sql: SQL_COMMERCIAL_EARLIEST_AI_USAGE,
    bind_count: 0,
    scope: "holding",
};

/// Retired `aiSnapshotGuard` simulation/deployment settings guard.
pub const AG_GUARD_AI_SNAPSHOT_SETTINGS: &str = "ag_guard_ai_snapshot_settings";
const SQL_GUARD_AI_SNAPSHOT_SETTINGS: &str =
    "COALESCE((SELECT version FROM ai_company_settings WHERE company_id=?),0)=?";
const GUARD_AI_SNAPSHOT_SETTINGS: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_AI_SNAPSHOT_SETTINGS,
    sql: SQL_GUARD_AI_SNAPSHOT_SETTINGS,
    bind_count: 2,
    scope: "holding",
};

/// Retired `aiSnapshotGuard` deployment-mode settings guard.
pub const AG_GUARD_AI_SNAPSHOT_DEPLOYMENT: &str = "ag_guard_ai_snapshot_deployment";
const SQL_GUARD_AI_SNAPSHOT_DEPLOYMENT: &str = "COALESCE((SELECT version FROM ai_company_settings WHERE company_id=?),0)=? AND COALESCE((SELECT mode FROM ai_company_settings WHERE company_id=?),'deployment')='deployment'";
const GUARD_AI_SNAPSHOT_DEPLOYMENT: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_AI_SNAPSHOT_DEPLOYMENT,
    sql: SQL_GUARD_AI_SNAPSHOT_DEPLOYMENT,
    bind_count: 3,
    scope: "holding",
};

/// Retired `aiSnapshotGuard` BYOK connection/revision guard.
pub const AG_GUARD_AI_SNAPSHOT_BYOK: &str = "ag_guard_ai_snapshot_byok";
const SQL_GUARD_AI_SNAPSHOT_BYOK: &str = "COALESCE((SELECT version FROM ai_company_settings WHERE company_id=?),0)=? AND EXISTS(SELECT 1 FROM ai_connections c JOIN ai_connection_revisions r ON r.connection_id=c.id AND r.revision=c.active_revision WHERE c.id=? AND c.company_id=? AND c.active_revision=? AND c.disabled=0 AND c.deleted_at IS NULL AND r.text_verified=1 AND (?='text' OR r.image_verified=1))";
const GUARD_AI_SNAPSHOT_BYOK: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_AI_SNAPSHOT_BYOK,
    sql: SQL_GUARD_AI_SNAPSHOT_BYOK,
    bind_count: 6,
    scope: "holding",
};

/// Retired `conversationTurns` ready-turn list.
pub const AG_RD_WORKSPACE_CONVERSATION_TURNS: &str = "ag_rd_workspace_conversation_turns";
const SQL_WORKSPACE_CONVERSATION_TURNS: &str = "SELECT t.id,t.question,t.paths_json,t.sources_json,t.answer_json,t.english_answer_json,t.state,t.created_at,e.governance_snapshot_json FROM ai_workspace_turns t LEFT JOIN ai_invocation_evidence e ON e.turn_id=t.id WHERE t.company_id=? AND t.user_id=? AND t.assignment_id=? AND t.scope_key=? AND t.conversation_key=? AND t.private_session_id=? AND t.state='ready' ORDER BY t.created_at DESC LIMIT 20";
const READ_WORKSPACE_CONVERSATION_TURNS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_WORKSPACE_CONVERSATION_TURNS,
    sql: SQL_WORKSPACE_CONVERSATION_TURNS,
    bind_count: 6,
    scope: "holding",
};

/// Retired `previousTurn` full turn read.
pub const AG_RD_WORKSPACE_TURN: &str = "ag_rd_workspace_turn";
const SQL_WORKSPACE_TURN: &str = "SELECT * FROM ai_workspace_turns WHERE id=?";
const READ_WORKSPACE_TURN: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_WORKSPACE_TURN,
    sql: SQL_WORKSPACE_TURN,
    bind_count: 1,
    scope: "holding",
};

/// Retired `translationTurn` state/answer read.
pub const AG_RD_WORKSPACE_TURN_STATE: &str = "ag_rd_workspace_turn_state";
const SQL_WORKSPACE_TURN_STATE: &str =
    "SELECT state,answer_json FROM ai_workspace_turns WHERE id=?";
const READ_WORKSPACE_TURN_STATE: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_WORKSPACE_TURN_STATE,
    sql: SQL_WORKSPACE_TURN_STATE,
    bind_count: 1,
    scope: "holding",
};

/// Retired assistant-rate caller-unit guard.
pub const AG_GUARD_ASSISTANT_RATE: &str = "ag_guard_assistant_rate";
const SQL_GUARD_ASSISTANT_RATE: &str =
    "(SELECT count(*) FROM ai_workspace_turns WHERE company_id=? AND created_at>?)<20";
const GUARD_ASSISTANT_RATE: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_ASSISTANT_RATE,
    sql: SQL_GUARD_ASSISTANT_RATE,
    bind_count: 2,
    scope: "holding",
};

/// Retired guided-intake previous-turn projection.
pub const AG_RD_GUIDED_INTAKE_PREVIOUS: &str = "ag_rd_guided_intake_previous";
const SQL_GUIDED_INTAKE_PREVIOUS: &str = "SELECT t.user_id,t.company_id,t.assignment_id,t.scope_key,t.question,t.paths_json,t.state,t.sources_json,t.answer_json,t.private_session_id,e.governance_snapshot_json FROM ai_workspace_turns t LEFT JOIN ai_invocation_evidence e ON e.turn_id=t.id WHERE t.id=?";
const READ_GUIDED_INTAKE_PREVIOUS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_GUIDED_INTAKE_PREVIOUS,
    sql: SQL_GUIDED_INTAKE_PREVIOUS,
    bind_count: 1,
    scope: "holding",
};

/// Retired executive approved-version search. Closed query/cursor variants
/// replace the former caller-appended filters: binds are
/// `[companyId, limitPlusOne]`, plus `(query, query)` and
/// `(cursorCreatedAt, cursorCreatedAt, cursorId)` in that order when present.
pub const AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS: &str =
    "ag_rd_executive_approved_version_rows";
pub const AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY: &str =
    "ag_rd_executive_approved_version_rows_query";
pub const AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_CURSOR: &str =
    "ag_rd_executive_approved_version_rows_cursor";
pub const AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY_CURSOR: &str =
    "ag_rd_executive_approved_version_rows_query_cursor";
const SQL_EXECUTIVE_APPROVED_VERSION_ROWS: &str = "SELECT v.id,v.agent_id,a.name agent_name,a.status agent_status,v.status version_status,\n        v.version_number,v.version,v.created_at,v.updated_at\n      FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id\n      WHERE a.company_id=? AND a.status='approved' AND v.status='approved' ORDER BY v.created_at DESC,v.id DESC LIMIT ?";
const SQL_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY: &str = "SELECT v.id,v.agent_id,a.name agent_name,a.status agent_status,v.status version_status,\n        v.version_number,v.version,v.created_at,v.updated_at\n      FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id\n      WHERE a.company_id=? AND a.status='approved' AND v.status='approved' AND (position(lower(?) in lower(a.name))>0 OR position(lower(?) in lower(v.version_number::text))>0) ORDER BY v.created_at DESC,v.id DESC LIMIT ?";
const SQL_EXECUTIVE_APPROVED_VERSION_ROWS_CURSOR: &str = "SELECT v.id,v.agent_id,a.name agent_name,a.status agent_status,v.status version_status,\n        v.version_number,v.version,v.created_at,v.updated_at\n      FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id\n      WHERE a.company_id=? AND a.status='approved' AND v.status='approved' AND (v.created_at<? OR (v.created_at=? AND v.id<?)) ORDER BY v.created_at DESC,v.id DESC LIMIT ?";
const SQL_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY_CURSOR: &str = "SELECT v.id,v.agent_id,a.name agent_name,a.status agent_status,v.status version_status,\n        v.version_number,v.version,v.created_at,v.updated_at\n      FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id\n      WHERE a.company_id=? AND a.status='approved' AND v.status='approved' AND (position(lower(?) in lower(a.name))>0 OR position(lower(?) in lower(v.version_number::text))>0) AND (v.created_at<? OR (v.created_at=? AND v.id<?)) ORDER BY v.created_at DESC,v.id DESC LIMIT ?";
const READ_EXECUTIVE_APPROVED_VERSION_ROWS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS,
    sql: SQL_EXECUTIVE_APPROVED_VERSION_ROWS,
    bind_count: 2,
    scope: "holding",
};
const READ_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY,
    sql: SQL_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY,
    bind_count: 4,
    scope: "holding",
};
const READ_EXECUTIVE_APPROVED_VERSION_ROWS_CURSOR: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_CURSOR,
    sql: SQL_EXECUTIVE_APPROVED_VERSION_ROWS_CURSOR,
    bind_count: 5,
    scope: "holding",
};
const READ_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY_CURSOR,
        sql: SQL_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY_CURSOR,
        bind_count: 7,
        scope: "holding",
    };

/// Retired executive invocation search. Closed query/cursor variants replace
/// the former caller-appended filters: binds are
/// `[companyId, fromMs, toExclusiveMs, limitPlusOne]`, plus `(query, query)`
/// and `(cursorCreatedAt, cursorCreatedAt, cursorId)` in that order.
pub const AG_RD_EXECUTIVE_INVOCATION_ROWS: &str = "ag_rd_executive_invocation_rows";
pub const AG_RD_EXECUTIVE_INVOCATION_ROWS_QUERY: &str =
    "ag_rd_executive_invocation_rows_query";
pub const AG_RD_EXECUTIVE_INVOCATION_ROWS_CURSOR: &str =
    "ag_rd_executive_invocation_rows_cursor";
pub const AG_RD_EXECUTIVE_INVOCATION_ROWS_QUERY_CURSOR: &str =
    "ag_rd_executive_invocation_rows_query_cursor";
const SQL_EXECUTIVE_INVOCATION_ROWS: &str =
    "SELECT e.id,e.turn_id,e.outcome,e.created_at FROM ai_invocation_evidence e\n      WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? ORDER BY e.created_at DESC,e.id DESC LIMIT ?";
const SQL_EXECUTIVE_INVOCATION_ROWS_QUERY: &str =
    "SELECT e.id,e.turn_id,e.outcome,e.created_at FROM ai_invocation_evidence e\n      WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? AND (position(lower(?) in lower(e.outcome))>0 OR position(lower(?) in lower(e.turn_id))>0) ORDER BY e.created_at DESC,e.id DESC LIMIT ?";
const SQL_EXECUTIVE_INVOCATION_ROWS_CURSOR: &str =
    "SELECT e.id,e.turn_id,e.outcome,e.created_at FROM ai_invocation_evidence e\n      WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? AND (e.created_at<? OR (e.created_at=? AND e.id<?)) ORDER BY e.created_at DESC,e.id DESC LIMIT ?";
const SQL_EXECUTIVE_INVOCATION_ROWS_QUERY_CURSOR: &str =
    "SELECT e.id,e.turn_id,e.outcome,e.created_at FROM ai_invocation_evidence e\n      WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? AND (position(lower(?) in lower(e.outcome))>0 OR position(lower(?) in lower(e.turn_id))>0) AND (e.created_at<? OR (e.created_at=? AND e.id<?)) ORDER BY e.created_at DESC,e.id DESC LIMIT ?";
const READ_EXECUTIVE_INVOCATION_ROWS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXECUTIVE_INVOCATION_ROWS,
    sql: SQL_EXECUTIVE_INVOCATION_ROWS,
    bind_count: 4,
    scope: "holding",
};
const READ_EXECUTIVE_INVOCATION_ROWS_QUERY: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXECUTIVE_INVOCATION_ROWS_QUERY,
    sql: SQL_EXECUTIVE_INVOCATION_ROWS_QUERY,
    bind_count: 6,
    scope: "holding",
};
const READ_EXECUTIVE_INVOCATION_ROWS_CURSOR: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXECUTIVE_INVOCATION_ROWS_CURSOR,
    sql: SQL_EXECUTIVE_INVOCATION_ROWS_CURSOR,
    bind_count: 7,
    scope: "holding",
};
const READ_EXECUTIVE_INVOCATION_ROWS_QUERY_CURSOR: NativeReadStatement =
    NativeReadStatement {
        kind: AG_RD_EXECUTIVE_INVOCATION_ROWS_QUERY_CURSOR,
        sql: SQL_EXECUTIVE_INVOCATION_ROWS_QUERY_CURSOR,
        bind_count: 9,
        scope: "holding",
    };

/// Retired executive approved-version point read.
pub const AG_RD_EXECUTIVE_APPROVED_VERSION: &str = "ag_rd_executive_approved_version";
const SQL_EXECUTIVE_APPROVED_VERSION: &str = "SELECT v.id,v.agent_id,a.name agent_name,a.status agent_status,v.status version_status,\n        v.version_number,v.version,v.created_at,v.updated_at\n      FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id\n      WHERE a.company_id=? AND a.status='approved' AND v.status='approved' AND v.id=? LIMIT 1";
const READ_EXECUTIVE_APPROVED_VERSION: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXECUTIVE_APPROVED_VERSION,
    sql: SQL_EXECUTIVE_APPROVED_VERSION,
    bind_count: 2,
    scope: "holding",
};

/// Retired executive invocation point read.
pub const AG_RD_EXECUTIVE_INVOCATION: &str = "ag_rd_executive_invocation";
const SQL_EXECUTIVE_INVOCATION: &str = "SELECT e.id,e.turn_id,e.outcome,e.created_at FROM ai_invocation_evidence e\n      WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? AND e.id=? LIMIT 1";
const READ_EXECUTIVE_INVOCATION: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXECUTIVE_INVOCATION,
    sql: SQL_EXECUTIVE_INVOCATION,
    bind_count: 4,
    scope: "holding",
};

/// Retired provider source snapshot witness read.
pub const AG_RD_PROVIDER_SOURCE_WITNESS: &str = "ag_rd_provider_source_witness";
const SQL_PROVIDER_SOURCE_WITNESS: &str = "SELECT jsonb_build_object('settings',(SELECT to_jsonb(s) FROM ai_company_settings s WHERE s.company_id=?),'connection',(SELECT to_jsonb(c) FROM ai_connections c WHERE c.company_id=? AND c.id=?),'revision',(SELECT to_jsonb(r) FROM ai_connection_revisions r WHERE r.connection_id=? AND r.revision=?))::text image";
const READ_PROVIDER_SOURCE_WITNESS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_PROVIDER_SOURCE_WITNESS,
    sql: SQL_PROVIDER_SOURCE_WITNESS,
    bind_count: 5,
    scope: "holding",
};

/// Retired records AI quota read. The fixed composition reuses the exported
/// records/social/expense/finance/executive projections byte for byte.
pub const AG_RD_RECORDS_AI_QUOTA: &str = "ag_rd_records_ai_quota";
const SQL_RECORDS_AI_QUOTA_READ: &str = "SELECT (SELECT COUNT(*) FROM social_ai_usage WHERE company_id=? AND month=?)+(SELECT COUNT(*) FROM expense_ai_usage WHERE company_id=? AND month=?)+(SELECT COUNT(*) FROM (SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM ai_workspace_turns UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM (SELECT \"company_id\",\"created_at\" FROM executive_generation_jobs) executive_generation_jobs) WHERE company_id=? AND month=?) used,COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100) allowance";
const READ_RECORDS_AI_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_RECORDS_AI_QUOTA,
    sql: SQL_RECORDS_AI_QUOTA_READ,
    bind_count: 7,
    scope: "holding",
};

/// Retired collaboration quota decision read.
pub const AG_RD_COLLABORATION_AGENT_QUOTA: &str = "ag_rd_collaboration_agent_quota";
const SQL_COLLABORATION_AGENT_QUOTA_READ: &str = "SELECT CASE WHEN\n      (SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?) +\n      (SELECT COUNT(*) FROM expense_ai_usage WHERE company_id=? AND month=?) +\n      (SELECT count(*) FROM (SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM ai_workspace_turns UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM (SELECT \"company_id\",\"created_at\" FROM executive_generation_jobs) executive_generation_jobs) calls WHERE company_id=? AND month=?) < COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100)\n      AND (SELECT count(*) FROM social_ai_usage WHERE company_id=? AND state='reserved' AND lease_until>?)<? AND (SELECT count(*) FROM social_ai_usage WHERE actor_id=? AND created_at>?)<? THEN 1 ELSE 0 END AS allowed";
const READ_COLLABORATION_AGENT_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_COLLABORATION_AGENT_QUOTA,
    sql: SQL_COLLABORATION_AGENT_QUOTA_READ,
    bind_count: 13,
    scope: "holding",
};

/// Retired records AI quota guard.
pub const AG_GUARD_RECORDS_AI_QUOTA: &str = "ag_guard_records_ai_quota";
const SQL_RECORDS_AI_QUOTA_GUARD: &str = "(SELECT COUNT(*) FROM social_ai_usage WHERE company_id=? AND month=?)+(SELECT COUNT(*) FROM expense_ai_usage WHERE company_id=? AND month=?)+(SELECT COUNT(*) FROM (SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM ai_workspace_turns UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM (SELECT \"company_id\",\"created_at\" FROM executive_generation_jobs) executive_generation_jobs) WHERE company_id=? AND month=?)<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100)";
const GUARD_RECORDS_AI_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_RECORDS_AI_QUOTA,
    sql: SQL_RECORDS_AI_QUOTA_GUARD,
    bind_count: 7,
    scope: "holding",
};

/// Retired collaboration Agent quota guard.
pub const AG_GUARD_COLLABORATION_AGENT_QUOTA: &str = "ag_guard_collaboration_agent_quota";
const SQL_COLLABORATION_AGENT_QUOTA_GUARD: &str = "(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?) + (SELECT COUNT(*) FROM expense_ai_usage WHERE company_id=? AND month=?) + (SELECT count(*) FROM (SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM ai_workspace_turns UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM (SELECT \"company_id\",\"created_at\" FROM executive_generation_jobs) executive_generation_jobs) calls WHERE company_id=? AND month=?) < COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100) AND (SELECT count(*) FROM social_ai_usage WHERE company_id=? AND state='reserved' AND lease_until>?)<? AND (SELECT count(*) FROM social_ai_usage WHERE actor_id=? AND created_at>?)<?";
const GUARD_COLLABORATION_AGENT_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_COLLABORATION_AGENT_QUOTA,
    sql: SQL_COLLABORATION_AGENT_QUOTA_GUARD,
    bind_count: 13,
    scope: "holding",
};

/// Retired collaboration AI quota guard.
pub const AG_GUARD_COLLABORATION_AI_QUOTA: &str = "ag_guard_collaboration_ai_quota";
const SQL_COLLABORATION_AI_QUOTA_GUARD: &str = "(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?) + (SELECT count(*) FROM (SELECT company_id,month FROM expense_ai_usage UNION ALL SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM ai_workspace_turns UNION ALL SELECT company_id,to_char(to_timestamp(created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') AS month FROM (SELECT \"company_id\",\"created_at\" FROM executive_generation_jobs) executive_generation_jobs) WHERE company_id=? AND month=?) < COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100) AND (SELECT count(*) FROM social_ai_usage WHERE company_id=? AND state='reserved' AND lease_until>?)<? AND (SELECT count(*) FROM social_ai_usage WHERE actor_id=? AND created_at>?)<?";
const GUARD_COLLABORATION_AI_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_COLLABORATION_AI_QUOTA,
    sql: SQL_COLLABORATION_AI_QUOTA_GUARD,
    bind_count: 11,
    scope: "holding",
};

/// Retired executive-generation quota guard.
pub const AG_GUARD_EXECUTIVE_GENERATION_QUOTA: &str = "ag_guard_executive_generation_quota";
const SQL_EXECUTIVE_GENERATION_QUOTA: &str = "(SELECT count(*) FROM executive_generation_jobs WHERE company_id=? AND created_at>=?)+(SELECT count(*) FROM ai_workspace_turns WHERE company_id=? AND created_at>=?)+(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*) FROM expense_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*) FROM (SELECT company_id,month FROM request_ai_usage UNION ALL SELECT company_id,month FROM finance_ai_usage) calls WHERE company_id=? AND month=?)<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100)";
const GUARD_EXECUTIVE_GENERATION_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_EXECUTIVE_GENERATION_QUOTA,
    sql: SQL_EXECUTIVE_GENERATION_QUOTA,
    bind_count: 11,
    scope: "holding",
};

/// Retired guided-intake assistant quota guard.
pub const AG_GUARD_GUIDED_INTAKE_QUOTA: &str = "ag_guard_guided_intake_quota";
const SQL_GUIDED_INTAKE_QUOTA: &str = "(SELECT count(*) FROM (SELECT company_id,created_at FROM ai_workspace_turns UNION ALL SELECT company_id,created_at FROM executive_generation_jobs UNION ALL SELECT company_id,created_at FROM finance_ai_usage) ai_calls WHERE company_id=? AND created_at>=?)+(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*) FROM expense_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*)::int count FROM request_ai_usage WHERE company_id=? AND month=?)<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100)";
const GUARD_GUIDED_INTAKE_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_GUIDED_INTAKE_QUOTA,
    sql: SQL_GUIDED_INTAKE_QUOTA,
    bind_count: 9,
    scope: "holding",
};

/// Retired workspace-assistant quota guard.
pub const AG_GUARD_WORKSPACE_ASSISTANT_QUOTA: &str = "ag_guard_workspace_assistant_quota";
const SQL_WORKSPACE_ASSISTANT_QUOTA: &str = "(SELECT count(*) FROM (SELECT company_id,created_at FROM ai_workspace_turns UNION ALL SELECT company_id,created_at FROM executive_generation_jobs UNION ALL SELECT company_id,created_at FROM finance_ai_usage) ai_calls WHERE company_id=? AND created_at>=?)+(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*) FROM expense_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*)::int count FROM request_ai_usage WHERE company_id=? AND month=?)<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100)";
const GUARD_WORKSPACE_ASSISTANT_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_WORKSPACE_ASSISTANT_QUOTA,
    sql: SQL_WORKSPACE_ASSISTANT_QUOTA,
    bind_count: 9,
    scope: "holding",
};

/// Retired workspace translation quota guard.
pub const AG_GUARD_WORKSPACE_TRANSLATION_QUOTA: &str = "ag_guard_workspace_translation_quota";
const SQL_WORKSPACE_TRANSLATION_QUOTA: &str = "(SELECT count(*) FROM (SELECT company_id,created_at FROM ai_workspace_turns UNION ALL SELECT company_id,created_at FROM executive_generation_jobs UNION ALL SELECT company_id,created_at FROM finance_ai_usage) calls WHERE company_id=? AND created_at>=?)+(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*) FROM expense_ai_usage WHERE company_id=? AND month=?)+(SELECT count(*)::int count FROM request_ai_usage WHERE company_id=? AND month=?)<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=?),100)";
const GUARD_WORKSPACE_TRANSLATION_QUOTA: NativeReadStatement = NativeReadStatement {
    kind: AG_GUARD_WORKSPACE_TRANSLATION_QUOTA,
    sql: SQL_WORKSPACE_TRANSLATION_QUOTA,
    bind_count: 9,
    scope: "holding",
};

/// Retired `approved-agent-versions` executive metric projection (census misc12: all breakdowns collapse). Binds `[companyId]`.
pub const AG_RD_EXEC_METRIC_APPROVED_VERSIONS: &str = "ag_rd_exec_metric_approved_versions";
const SQL_EXEC_METRIC_APPROVED_VERSIONS: &str = r#"SELECT 'Approved versions' label,count(*)::text value FROM agent_versions v JOIN agent_catalog c ON c.id=v.agent_id WHERE c.company_id=? AND c.status='approved' AND v.status='approved'"#;
const READ_EXEC_METRIC_APPROVED_VERSIONS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXEC_METRIC_APPROVED_VERSIONS,
    sql: SQL_EXEC_METRIC_APPROVED_VERSIONS,
    bind_count: 1,
    scope: "holding",
};

/// Retired `agent-invocation-outcomes` executive metric projection, status breakdown. Binds `[companyId, fromMs, toExclusiveMs]`.
pub const AG_RD_EXEC_METRIC_INVOCATION_STATUS: &str = "ag_rd_exec_metric_invocation_status";
const SQL_EXEC_METRIC_INVOCATION_STATUS: &str = r#"SELECT e.outcome label,count(*)::text value FROM ai_invocation_evidence e WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_INVOCATION_STATUS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXEC_METRIC_INVOCATION_STATUS,
    sql: SQL_EXEC_METRIC_INVOCATION_STATUS,
    bind_count: 3,
    scope: "holding",
};

/// Retired `agent-invocation-outcomes` executive metric projection, month/default breakdown (all non-status breakdowns collapse here). Binds `[companyId, fromMs, toExclusiveMs]`.
pub const AG_RD_EXEC_METRIC_INVOCATION_MONTH: &str = "ag_rd_exec_metric_invocation_month";
const SQL_EXEC_METRIC_INVOCATION_MONTH: &str = r#"SELECT to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM ai_invocation_evidence e WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1"#;
const READ_EXEC_METRIC_INVOCATION_MONTH: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_EXEC_METRIC_INVOCATION_MONTH,
    sql: SQL_EXEC_METRIC_INVOCATION_MONTH,
    bind_count: 3,
    scope: "holding",
};

/// Retired AI gateway reservation-facts probe: bootstrap/company scope fences plus already-reserved witness. Binds `[holdingId, companyId, companyId, requestId]`.
pub const AG_RD_GATEWAY_RESERVATION_FACTS: &str = "ag_rd_gateway_reservation_facts";
const SQL_GATEWAY_RESERVATION_FACTS: &str = r#"SELECT (EXISTS(SELECT 1 FROM beta_bootstrap h WHERE h.singleton=1 AND h.holding_id=?) OR EXISTS(SELECT 1 FROM organization_nodes n WHERE n.id=? AND n.kind='company' AND n.company_id=? AND n.status='active')) scope_valid,EXISTS(SELECT 1 FROM ai_gateway_requests r WHERE r.id=?) already_reserved"#;
const READ_GATEWAY_RESERVATION_FACTS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_GATEWAY_RESERVATION_FACTS,
    sql: SQL_GATEWAY_RESERVATION_FACTS,
    bind_count: 4,
    scope: "holding",
};

/// Inert one-row placeholder returned after a successful native owner write.
/// Binds `[]`; the TypeScript write transport plans this kind before the
/// write crosses the wire and prepares the returned statement on the
/// caller's unit so existing caller batches keep their shape.
pub const AG_RD_OWNER_WRITE_NOOP: &str = "ag_rd_owner_write_noop";
const SQL_OWNER_WRITE_NOOP: &str = "SELECT 1";
const READ_OWNER_WRITE_NOOP: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_OWNER_WRITE_NOOP,
    sql: SQL_OWNER_WRITE_NOOP,
    bind_count: 0,
    scope: "holding",
};

/// Retired hospitality closed workspace-turns projection. Binds `[]`; callers
/// embedding the projection retain their own guards and filters.
pub const AG_RD_HOSPITALITY_WORKSPACE_TURNS: &str = "ag_rd_hospitality_workspace_turns";
const SQL_HOSPITALITY_WORKSPACE_TURNS: &str = r#"SELECT "id","company_id","user_id","assignment_id","scope_key","conversation_key","question","paths_json","sources_json","answer_json","state","error","created_at","updated_at","english_answer_json","private_session_id" FROM ai_workspace_turns"#;
const READ_HOSPITALITY_WORKSPACE_TURNS: NativeReadStatement = NativeReadStatement {
    kind: AG_RD_HOSPITALITY_WORKSPACE_TURNS,
    sql: SQL_HOSPITALITY_WORKSPACE_TURNS,
    bind_count: 0,
    scope: "holding",
};

const KINDS: &[NativeReadStatement] = &[
    READ_POLICY_CANDIDATES,
    READ_ACTIVE_PRIVATE_SESSION,
    GUARD_PRIVATE_SESSION,
    GUARD_DEFAULT_POLICY,
    GUARD_APPROVED_POLICY,
    READ_LATEST_PRIVATE_SESSION,
    READ_AI_CONNECTION,
    READ_AI_CONNECTION_REVISION,
    READ_AI_COMPANY_SETTINGS,
    READ_HOME_AI_NAME,
    READ_HOME_NAME_HISTORY_EXISTS,
    READ_AI_CONNECTIONS,
    READ_AI_PROVIDER_USAGE,
    READ_AI_GATEWAY_POLICY,
    READ_COMMERCIAL_AI_USAGE,
    READ_COMMERCIAL_EARLIEST_AI_USAGE,
    GUARD_AI_SNAPSHOT_SETTINGS,
    GUARD_AI_SNAPSHOT_DEPLOYMENT,
    GUARD_AI_SNAPSHOT_BYOK,
    READ_WORKSPACE_CONVERSATION_TURNS,
    READ_WORKSPACE_TURN,
    READ_WORKSPACE_TURN_STATE,
    GUARD_ASSISTANT_RATE,
    READ_GUIDED_INTAKE_PREVIOUS,
    READ_EXECUTIVE_APPROVED_VERSION_ROWS,
    READ_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY,
    READ_EXECUTIVE_APPROVED_VERSION_ROWS_CURSOR,
    READ_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY_CURSOR,
    READ_EXECUTIVE_INVOCATION_ROWS,
    READ_EXECUTIVE_INVOCATION_ROWS_QUERY,
    READ_EXECUTIVE_INVOCATION_ROWS_CURSOR,
    READ_EXECUTIVE_INVOCATION_ROWS_QUERY_CURSOR,
    READ_EXECUTIVE_APPROVED_VERSION,
    READ_EXECUTIVE_INVOCATION,
    READ_PROVIDER_SOURCE_WITNESS,
    READ_RECORDS_AI_QUOTA,
    READ_COLLABORATION_AGENT_QUOTA,
    GUARD_RECORDS_AI_QUOTA,
    GUARD_COLLABORATION_AGENT_QUOTA,
    GUARD_COLLABORATION_AI_QUOTA,
    GUARD_EXECUTIVE_GENERATION_QUOTA,
    GUARD_GUIDED_INTAKE_QUOTA,
    GUARD_WORKSPACE_ASSISTANT_QUOTA,
    GUARD_WORKSPACE_TRANSLATION_QUOTA,
    READ_EXEC_METRIC_APPROVED_VERSIONS,
    READ_EXEC_METRIC_INVOCATION_STATUS,
    READ_EXEC_METRIC_INVOCATION_MONTH,
    READ_GATEWAY_RESERVATION_FACTS,
    READ_OWNER_WRITE_NOOP,
    READ_HOSPITALITY_WORKSPACE_TURNS,
];

/// Resolve one allow-listed read or guard kind to its exact statement.
pub fn read_statement(kind: &str) -> Option<NativeReadStatement> {
    KINDS.iter().copied().find(|statement| statement.kind == kind)
}

pub fn is_read(kind: &str) -> bool {
    read_statement(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Count positional placeholders outside single-quoted literals. The
    /// retired default-policy guard embeds a literal `'?'` in its path prefix
    /// expression, so a naive `matches('?')` would over-count it.
    fn placeholders(sql: &str) -> usize {
        let mut count = 0;
        let mut quoted = false;
        for byte in sql.bytes() {
            match byte {
                b'\'' => quoted = !quoted,
                b'?' if !quoted => count += 1,
                _ => {}
            }
        }
        count
    }

    #[test]
    fn closed_registry_is_placeholder_exact() {
        for statement in KINDS {
            assert!(!statement.sql.is_empty());
            assert_eq!(
                placeholders(statement.sql),
                statement.bind_count,
                "{} bind mismatch",
                statement.kind
            );
            assert_eq!(read_statement(statement.kind), Some(*statement));
        }
        assert!(!is_read("ag_rd_unknown"));
        assert_eq!(read_statement("ag_rd_unknown"), None);
    }

    #[test]
    fn retired_agent_literals_are_byte_exact() {
        assert_eq!(
            read_statement(AG_RD_ACTIVE_PRIVATE_SESSION).unwrap().sql,
            "SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status='active' AND c.expires_at>?"
        );
        assert_eq!(
            read_statement(AG_GUARD_PRIVATE_SESSION).unwrap().sql,
            "EXISTS(SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status='active' AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"
        );
        assert_eq!(
            read_statement(AG_RD_LATEST_PRIVATE_SESSION).unwrap().sql,
            "SELECT s.id,s.generation,c.status,c.expires_at FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.company_id=? AND s.user_id=? AND s.assignment_id=? AND s.scope_key=? AND s.conversation_key=? ORDER BY s.generation DESC LIMIT 1"
        );
        assert_eq!(
            read_statement(AG_RD_AI_CONNECTION).unwrap().sql,
            "SELECT * FROM ai_connections WHERE id=? AND company_id=? AND deleted_at IS NULL"
        );
        assert_eq!(
            read_statement(AG_RD_HOME_AI_NAME).unwrap().sql,
            "SELECT home_ai_name FROM ai_company_settings WHERE company_id=?"
        );
        assert_eq!(
            read_statement(AG_RD_HOME_NAME_HISTORY_EXISTS).unwrap().sql,
            "SELECT 1 FROM ai_home_name_history WHERE company_id=? AND name=?"
        );
        assert_eq!(
            read_statement(AG_RD_OWNER_WRITE_NOOP).unwrap().sql,
            "SELECT 1"
        );
        assert_eq!(
            read_statement(AG_RD_OWNER_WRITE_NOOP).unwrap().bind_count,
            0
        );
        assert_eq!(
            read_statement(AG_RD_HOSPITALITY_WORKSPACE_TURNS).unwrap().sql,
            r#"SELECT "id","company_id","user_id","assignment_id","scope_key","conversation_key","question","paths_json","sources_json","answer_json","state","error","created_at","updated_at","english_answer_json","private_session_id" FROM ai_workspace_turns"#
        );
        assert_eq!(
            read_statement(AG_RD_HOSPITALITY_WORKSPACE_TURNS)
                .unwrap()
                .bind_count,
            0
        );
        assert_eq!(
            read_statement(AG_RD_COMMERCIAL_EARLIEST_AI_USAGE)
                .unwrap()
                .sql,
            "SELECT MIN(created_at) earliest FROM ai_provider_usage"
        );
        assert_eq!(
            read_statement(AG_RD_AI_GATEWAY_POLICY).unwrap().sql,
            SQL_AI_GATEWAY_POLICY
        );
        assert_eq!(
            read_statement(AG_RD_COMMERCIAL_AI_USAGE).unwrap().sql,
            SQL_COMMERCIAL_AI_USAGE
        );
        assert_eq!(
            read_statement(AG_RD_WORKSPACE_TURN).unwrap().sql,
            "SELECT * FROM ai_workspace_turns WHERE id=?"
        );
        assert_eq!(
            read_statement(AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS)
                .unwrap()
                .sql,
            "SELECT v.id,v.agent_id,a.name agent_name,a.status agent_status,v.status version_status,\n        v.version_number,v.version,v.created_at,v.updated_at\n      FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id\n      WHERE a.company_id=? AND a.status='approved' AND v.status='approved' ORDER BY v.created_at DESC,v.id DESC LIMIT ?"
        );
        assert_eq!(
            read_statement(AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY)
                .unwrap()
                .bind_count,
            4
        );
        assert_eq!(
            read_statement(AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_CURSOR)
                .unwrap()
                .bind_count,
            5
        );
        assert_eq!(
            read_statement(AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS_QUERY_CURSOR)
                .unwrap()
                .sql,
            "SELECT v.id,v.agent_id,a.name agent_name,a.status agent_status,v.status version_status,\n        v.version_number,v.version,v.created_at,v.updated_at\n      FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id\n      WHERE a.company_id=? AND a.status='approved' AND v.status='approved' AND (position(lower(?) in lower(a.name))>0 OR position(lower(?) in lower(v.version_number::text))>0) AND (v.created_at<? OR (v.created_at=? AND v.id<?)) ORDER BY v.created_at DESC,v.id DESC LIMIT ?"
        );
        assert_eq!(
            read_statement(AG_RD_EXECUTIVE_INVOCATION_ROWS)
                .unwrap()
                .sql,
            "SELECT e.id,e.turn_id,e.outcome,e.created_at FROM ai_invocation_evidence e\n      WHERE e.company_id=? AND e.created_at>=? AND e.created_at<? ORDER BY e.created_at DESC,e.id DESC LIMIT ?"
        );
        assert_eq!(
            read_statement(AG_RD_EXECUTIVE_INVOCATION_ROWS_QUERY)
                .unwrap()
                .bind_count,
            6
        );
        assert_eq!(
            read_statement(AG_RD_EXECUTIVE_INVOCATION_ROWS_CURSOR)
                .unwrap()
                .bind_count,
            7
        );
        assert_eq!(
            read_statement(AG_RD_EXECUTIVE_INVOCATION_ROWS_QUERY_CURSOR)
                .unwrap()
                .bind_count,
            9
        );
        assert_eq!(
            read_statement(AG_RD_POLICY_CANDIDATES).unwrap().sql,
            "SELECT x.id,x.version assignment_version,x.scope_path,x.pool_id,x.agent_version_id,\n      v.version version_revision,v.prompt,v.allowed_sources_json,v.status version_status,\n      c.version catalog_version,c.status catalog_status,p.version pool_version,p.status pool_status\n     FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id\n     JOIN agent_catalog c ON c.id=v.agent_id LEFT JOIN agent_pools p ON p.id=x.pool_id\n     WHERE x.company_id=? AND c.company_id=x.company_id AND x.status='active'\n       AND (x.user_id=? OR EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=x.pool_id AND m.user_id=? AND m.revoked_at IS NULL))\n     ORDER BY length(x.scope_path) DESC,x.created_at DESC,x.id"
        );
        assert_eq!(
            read_statement(AG_GUARD_DEFAULT_POLICY).unwrap().sql,
            "NOT EXISTS(SELECT 1 FROM agent_assignments x WHERE x.company_id=? AND x.status='active'\n    AND (x.scope_path='/' OR ?=x.scope_path OR starts_with(?,x.scope_path||'/') OR starts_with(?,x.scope_path||'?'))\n    AND (x.user_id=? OR EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=x.pool_id AND m.user_id=? AND m.revoked_at IS NULL)))"
        );
        assert_eq!(
            read_statement(AG_RD_WORKSPACE_CONVERSATION_TURNS).unwrap().sql,
            "SELECT t.id,t.question,t.paths_json,t.sources_json,t.answer_json,t.english_answer_json,t.state,t.created_at,e.governance_snapshot_json FROM ai_workspace_turns t LEFT JOIN ai_invocation_evidence e ON e.turn_id=t.id WHERE t.company_id=? AND t.user_id=? AND t.assignment_id=? AND t.scope_key=? AND t.conversation_key=? AND t.private_session_id=? AND t.state='ready' ORDER BY t.created_at DESC LIMIT 20"
        );
    }
}
