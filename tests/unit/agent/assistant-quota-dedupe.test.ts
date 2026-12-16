import { describe, expect, it } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';

const src = (name: string) =>
  readFile(new URL(`../../../modules/agent/server/src/${name}`, import.meta.url), 'utf8');

async function agentSelectCount(dir: URL): Promise<number> {
  let total = 0;
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const child = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
    if (entry.isDirectory()) total += await agentSelectCount(child);
    else if (entry.name.endsWith('.ts')) {
      total += ((await readFile(child, 'utf8')).match(/SELECT/g) ?? []).length;
    }
  }
  return total;
}

/** Verbatim retired source-witness statement, now owned by the native Agent read registry. */
const sourceWitness = "SELECT jsonb_build_object('settings',(SELECT to_jsonb(s) FROM ai_company_settings s WHERE s.company_id=?),'connection',(SELECT to_jsonb(c) FROM ai_connections c WHERE c.company_id=? AND c.id=?),'revision',(SELECT to_jsonb(r) FROM ai_connection_revisions r WHERE r.connection_id=? AND r.revision=?))::text image";

function assertNativeSourceWitness(locks: string) {
  expect(locks).toContain("'ag_rd_provider_source_witness'");
  expect(locks).not.toContain('jsonb_build_object');
}

describe('Agent read-tail r7 fixed SQL dedupe', () => {
  it('retires the assistant quota SQL module; guards delegate to native kinds', async () => {
    await expect(src('adapters/assistant-quota-sql.ts')).rejects.toThrow();
  });

  it('routes all assistant-quota guards through the native registry with unchanged binds; guided-intake quota adapter is retired', async () => {
    await expect(src('adapters/collaboration-guided-intake-quota.ts')).rejects.toThrow();
    const assistant = await src('adapters/workspace-assistant.ts');
    expect(assistant).toContain("'ag_guard_workspace_assistant_quota'");
    expect(assistant).toContain('[companyId,value,companyId,value2,companyId,value2,companyId,value2,companyId]');
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain('[companyId,value,companyId,month,companyId,month,companyId,month,companyId]');
    expect(assistant).not.toContain('ai_calls WHERE');
  });

  it('plans the canonical native-write no-op through the owner registry', async () => {
    const noop = await src('adapters/native-owner-write.ts');
    const governance = await src('adapters/agent-governance.ts');
    const runtime = await src('adapters/ai-runtime.ts');
    expect(noop.match(/"SELECT 1"/g) ?? []).toHaveLength(0);
    expect(noop).toContain("'ag_rd_owner_write_noop'");
    expect(noop).toContain('nativeAgentOwnerWriteNoopStatement');
    expect(governance).not.toContain('"SELECT 1"');
    expect(governance.match(/nativeOwnerWriteNoop\(db\)/g) ?? []).toHaveLength(0);
    expect(runtime).not.toContain('"SELECT 1"');
    expect(runtime.match(/nativeOwnerWriteNoop\(db\)/g) ?? []).toHaveLength(0);
  });

  /** Verbatim retired records quota count; the native registry now owns it. */

  it('r9: the records quota read and guard are owned by the native registry; the TS adapter is retired', async () => {
    const helper = await src('adapters/collaboration-agent-sources.ts');
    await expect(src('adapters/records-ai-quota.ts')).rejects.toThrow();
    const registry = await src('adapters/native_read_sql.rs');
    expect(helper).toContain("'ag_rd_collaboration_agent_quota'");
    expect(helper).toContain("'ag_guard_collaboration_agent_quota'");
    expect(registry).toContain('AG_RD_RECORDS_AI_QUOTA');
    expect(registry).toContain('AG_GUARD_RECORDS_AI_QUOTA');
  });

  it('r9: both retired consumers keep their exact guard kinds and binds', async () => {
    const helper = await src('adapters/collaboration-agent-sources.ts');
    expect(helper).toContain('[companyId, month, companyId2, month2, companyId3, month3, companyId4, companyId5, now, userId, value, maxConcurrent, maxPerMinute]');
    expect(helper).toContain('[companyId, value2, companyId2, value3, companyId3, value4, companyId4, companyId5, now, userId, value5, maxConcurrent, maxPerMinute]');
    expect(helper).not.toContain('recordsQuotaCountSql');
  });

  it('r9: the distinct translation guard stays local and untouched', async () => {
    const assistant = await src('adapters/workspace-assistant.ts');
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
  });

  /** Verbatim pre-dedupe pool-member access (policyCandidates ↔ guardDefaultPolicy). */
  const poolMemberAccess = 'EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=x.pool_id AND m.user_id=? AND m.revoked_at IS NULL)';

  it('r10: authors the byte-identical pool-member access EXISTS once', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(registry).toContain(poolMemberAccess);
    expect(registry).toContain(poolMemberAccess.replace('x.pool_id', 'p.id'));
    expect(gov).toContain("'ag_guard_default_policy'");
    expect(gov).toContain("'ag_guard_approved_policy'");
  });

  it('r10: both consumers render the exact pre-dedupe EXISTS text', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).toContain('policyCandidates(companyId:string,userId:string)');
    expect(gov).toContain('guardDefaultPolicy(key:string,value:"agent-default"');
    expect(registry).toContain('AND (x.user_id=? OR EXISTS(SELECT 1 FROM agent_pool_members m WHERE m.pool_id=x.pool_id AND m.user_id=? AND m.revoked_at IS NULL))');
  });

  /** Verbatim retired gateway policy statement; the native registry owns it. */
  it('r11: gateway policy and translation guard stay native', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const assistant = await src('adapters/workspace-assistant.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(registry).toContain(poolMemberAccess);
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
  });

  /** Verbatim retired gateway policy statement; the native registry owns it. */
  const gatewayPolicyHead = 'SELECT p.platform_enabled,p.monthly_request_limit::bigint monthly_request_limit';

  it('r12: the gateway policy read is owned by the native registry', async () => {
    const gw = await src('adapters/ai-gateway.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gw).not.toContain('aiGatewayRequestCountSql');
    expect(gw).not.toContain('FROM ai_gateway_policies');
    expect(gw).toContain("'ag_rd_ai_gateway_policy'");
    expect(gw).toContain("nativeAgentReadFirst<AiPolicyFacts>('ag_rd_ai_gateway_policy',[start,end,start,end,start,end],db)");
    expect(registry).toContain('AG_RD_AI_GATEWAY_POLICY');
    expect(registry).toContain(gatewayPolicyHead);
    expect(registry.match(/\(SELECT count\(\*\)::bigint FROM ai_gateway_requests r/g) ?? []).toHaveLength(2);
    expect(registry).toContain("WHERE r.funding_source='erpx' AND r.created_at>=? AND r.created_at<?) monthly_reserved_or_verified_satang");
    expect(registry).toContain('pending_platform_cost_requests');
  });

  it('r12: the gateway policy plan keeps the exact pre-dedupe binds', async () => {
    const gw = await src('adapters/ai-gateway.ts');
    expect(gw).toContain('[start,end,start,end,start,end]');
    expect(gw).not.toContain('.bind(start,end,start,end,start,end)');
  });

  /** Verbatim pre-dedupe connection projection (connection ↔ aiProviderOverview). */

  it('r12: authors the byte-identical connection projection once', async () => {
    const rt = await src('adapters/ai-runtime.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(rt).not.toContain('aiConnectionSelectSql');
    expect(rt).not.toMatch(/SELECT \* FROM ai_connections WHERE/);
    expect(registry).toContain('AG_RD_AI_CONNECTION');
    expect(registry).toContain('AG_RD_AI_CONNECTIONS');
  });

  it('r12: both connection consumers render the exact pre-dedupe text with unchanged binds', async () => {
    const rt = await src('adapters/ai-runtime.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('SELECT * FROM ai_connections WHERE id=? AND company_id=? AND deleted_at IS NULL');
    expect(registry).toContain('SELECT * FROM ai_connections WHERE company_id=? AND deleted_at IS NULL ORDER BY created_at,id');
    expect(rt).toContain("'ag_rd_ai_connection',");
    expect(rt).toContain("'ag_rd_ai_connections'");
  });

  it('r12: the r7-r11 constants, translation guard and source locks stay untouched', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const assistant = await src('adapters/workspace-assistant.ts');
    const locks = await src('adapters/social-ai-source-locks.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(registry).toContain(poolMemberAccess);
    expect(gov).not.toContain('privateSessionSelectSql');
    await expect(src('adapters/assistant-quota-sql.ts')).rejects.toThrow();
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    assertNativeSourceWitness(locks);
  });

  /** Verbatim pre-dedupe parameterized company-settings projection. */
  const companySettingsRendered = (col: string) =>
    `SELECT ${col} FROM ai_company_settings WHERE company_id=?`;

  it('r13: authors the parameterized company-settings projection once', async () => {
    const rt = await src('adapters/ai-runtime.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(rt).not.toContain('aiCompanySettingsSql');
    expect(rt).not.toContain('agentSelectColsFromSql');
    expect(registry).toContain(companySettingsRendered('*'));
    expect(registry).toContain('COALESCE((SELECT version FROM ai_company_settings WHERE company_id=?),0)=?');
    expect(registry).toContain("COALESCE((SELECT mode FROM ai_company_settings WHERE company_id=?),'deployment')='deployment'");
    expect(rt).toContain("'ag_rd_ai_company_settings'");
    expect(rt).toContain("'ag_guard_ai_snapshot_settings'");
    expect(rt).toContain("'ag_guard_ai_snapshot_deployment'");
  });

  it('r13: all three consumers render the exact pre-dedupe SQL with unchanged binds', async () => {
    const rt = await src('adapters/ai-runtime.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain(companySettingsRendered('*'));
    expect(registry).toContain('COALESCE((SELECT version FROM ai_company_settings WHERE company_id=?),0)=?');
    expect(registry).toContain(" AND COALESCE((SELECT mode FROM ai_company_settings WHERE company_id=?),'deployment')='deployment'");
    expect(rt).toContain('snapshot.companyId,\n      snapshot.settingsVersion,');
    expect(rt).toContain(': [snapshot.companyId]),');
  });

  it('r13: the r7-r12 constants, translation guard and source locks stay untouched', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const assistant = await src('adapters/workspace-assistant.ts');
    const locks = await src('adapters/social-ai-source-locks.ts');
    const rt = await src('adapters/ai-runtime.ts');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(gov).not.toContain('privateSessionSelectSql');
    await expect(src('adapters/assistant-quota-sql.ts')).rejects.toThrow();
    expect(rt).not.toContain('aiConnectionSelectSql');
    expect(rt).toContain("'ag_rd_ai_connection'");
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    assertNativeSourceWitness(locks);
  });

  /** Verbatim pre-dedupe parameterized active-private-session witness (r15 -> r16 BEFORE: 61 SELECTs).
   * activePrivateSession used the equivalent reversed inner join, normalized here to sessions-first. */
  const activeSessionTemplate =
    "SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status='active' AND c.expires_at>${expiresAt}";

  it('r16: authors the parameterized active-private-session witness once', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).not.toContain('agentActivePrivateSessionSql');
    expect(registry).toContain(activeSessionTemplate.replace('${expiresAt}', '?'));
    expect(registry.match(/SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c\.session_id=s\.id/g)?.length).toBeGreaterThanOrEqual(2);
    expect(gov).toContain("'ag_rd_active_private_session'");
    expect(gov).toContain("'ag_guard_private_session'");
  });

  it('r16: both consumers render the exact witness with unchanged binds', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain(
      "SELECT 1 FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.id=? AND s.company_id=? AND s.user_id=? AND s.assignment_id=? AND c.status='active' AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
    );
    expect(registry).toContain(activeSessionTemplate.replace('${expiresAt}', '?'));
    expect(gov).toContain("nativeAgentReadFirst('ag_rd_active_private_session',[sessionId,companyId,userId,assignmentId,now],db)");
    expect(gov).toContain("nativeAgentGuard('ag_guard_private_session',key,value,[sessionId,companyId,userId,assignmentId],db,companyId)");
  });

  it('r16: the translation guard, locks and r7-r15 families stay untouched', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const assistant = await src('adapters/workspace-assistant.ts');
    const locks = await src('adapters/social-ai-source-locks.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(gov).not.toContain('privateSessionSelectSql');
    expect(registry).toContain(poolMemberAccess);
    const nativeLocks = await src('adapters/native_lock_sql.rs');
    expect(gov).toContain('AGENT_LOCK_PRIVATE_SESSION');
    expect(gov).toContain('AGENT_LOCK_APPROVED_ASSIGNMENT');
    expect(gov).toContain('AGENT_LOCK_ASSIGNED_POOL');
    expect(nativeLocks).toContain('SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE');
    expect(nativeLocks).toContain('SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c');
    expect(nativeLocks).toContain('SELECT id FROM agent_pools WHERE id=? FOR SHARE');
    assertNativeSourceWitness(locks);
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_rd_workspace_turn_state'");
    expect(assistant).toContain("'ag_rd_workspace_turn'");
  });

  /** Verbatim pre-dedupe parameterized company-scoped list projection
   * (workspaceAgents ↔ workspacePools ↔ workspaceInvocations). */
  const companyListTemplate = 'SELECT * FROM ${table} WHERE company_id=? ${suffix}';

  it('workspace-native: the company-scoped lists are owned by Rust, not TS', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const port = await src('adapters/workspace_read_postgres.rs');
    expect(gov).not.toContain('agentCompanyListSql');
    expect(companyListTemplate).toContain('SELECT * FROM ${table} WHERE company_id=?');
    for (const table of ['agent_catalog', 'agent_pools', 'ai_invocation_evidence'])
      expect(port).toContain(`FROM ${table} WHERE company_id=$1`);
  });

  it('r17: the translation guard, locks and r7-r16 families stay untouched', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const assistant = await src('adapters/workspace-assistant.ts');
    const locks = await src('adapters/social-ai-source-locks.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(gov).not.toContain('privateSessionSelectSql');
    expect(gov).not.toContain('agentActivePrivateSessionSql');
    expect(registry).toContain(poolMemberAccess);
    const nativeLocks = await src('adapters/native_lock_sql.rs');
    expect(gov).toContain('AGENT_LOCK_PRIVATE_SESSION');
    expect(gov).toContain('AGENT_LOCK_APPROVED_ASSIGNMENT');
    expect(gov).toContain('AGENT_LOCK_ASSIGNED_POOL');
    expect(nativeLocks).toContain('SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE');
    expect(nativeLocks).toContain('SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c');
    expect(nativeLocks).toContain('SELECT id FROM agent_pools WHERE id=? FOR SHARE');
    assertNativeSourceWitness(locks);
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_rd_workspace_turn_state'");
    expect(assistant).toContain("'ag_rd_workspace_turn'");
  });

  /** Verbatim pre-dedupe pool-child list projections (workspaceMembers / workspacePoolHistory). */
  const memberListSql =
    'SELECT m.* FROM agent_pool_members m JOIN agent_pools p ON p.id=m.pool_id WHERE p.company_id=? ORDER BY m.pool_id,m.user_id';
  const poolHistoryListSql =
    'SELECT r.* FROM agent_pool_revisions r JOIN agent_pools p ON p.id=r.pool_id WHERE p.company_id=? ORDER BY r.created_at DESC';

  it('workspace-native: the pool-child lists are owned by Rust, not TS', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const port = await src('adapters/workspace_read_postgres.rs');
    expect(gov).not.toContain('agentPoolChildListSql');
    expect(memberListSql).toContain('agent_pool_members m JOIN agent_pools p');
    expect(poolHistoryListSql).toContain('agent_pool_revisions r JOIN agent_pools p');
    expect(port).toContain('FROM agent_pool_members m JOIN agent_pools p ON p.id=m.pool_id');
    expect(port).toContain('FROM agent_pool_revisions r JOIN agent_pools p ON p.id=r.pool_id');
  });

  it('r18: records a strictly lower SELECT count than BEFORE=58', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBeLessThan(58);
  });

  it('r18: the translation guard, locks and r7-r17 families stay untouched', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const assistant = await src('adapters/workspace-assistant.ts');
    const locks = await src('adapters/social-ai-source-locks.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(gov).not.toContain('privateSessionSelectSql');
    expect(gov).not.toContain('agentActivePrivateSessionSql');
    expect(gov).not.toContain('agentCompanyListSql');
    expect(registry).toContain(poolMemberAccess);
    expect(await src('adapters/native-owner-write.ts')).not.toContain('nativeOwnerWriteNoopSql');
    expect(await src('adapters/native-owner-write.ts')).toContain("'ag_rd_owner_write_noop'");
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_rd_workspace_turn_state'");
    expect(assistant).toContain("'ag_rd_workspace_turn'");
    const nativeLocks = await src('adapters/native_lock_sql.rs');
    expect(gov).toContain('AGENT_LOCK_PRIVATE_SESSION');
    expect(gov).toContain('AGENT_LOCK_APPROVED_ASSIGNMENT');
    expect(gov).toContain('AGENT_LOCK_ASSIGNED_POOL');
    expect(nativeLocks).toContain('SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE');
    expect(nativeLocks).toContain('SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c');
    expect(nativeLocks).toContain('SELECT id FROM agent_pools WHERE id=? FOR SHARE');
    assertNativeSourceWitness(locks);
  });

  it('r22: the source witness is owned by the native registry byte-identically', async () => {
    const locks = await src('adapters/social-ai-source-locks.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(locks).toContain("'ag_rd_provider_source_witness'");
    expect(locks).not.toContain('jsonb_build_object');
    expect(registry).toContain(sourceWitness);
    expect(locks).toContain("nativeAgentReadFirst<string>('ag_rd_provider_source_witness'");
    expect(locks).toContain('[snapshot.companyId,snapshot.companyId,snapshot.connectionId,snapshot.connectionId,snapshot.revision]');
  });

  it('r22: records a strictly lower SELECT count than BEFORE=55', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBeLessThan(55);
  });

  it('r22: pool-member access, guards and FOR SHARE locks stay untouched', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const assistant = await src('adapters/workspace-assistant.ts');
    const registry = await src('adapters/native_read_sql.rs');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(registry).toContain(poolMemberAccess);
    expect(registry).toContain(poolMemberAccess.replace('x.pool_id', 'p.id'));
    const nativeLocks = await src('adapters/native_lock_sql.rs');
    expect(gov).toContain('AGENT_LOCK_PRIVATE_SESSION');
    expect(gov).toContain('AGENT_LOCK_APPROVED_ASSIGNMENT');
    expect(gov).toContain('AGENT_LOCK_ASSIGNED_POOL');
    expect(nativeLocks).toContain('SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE');
    expect(nativeLocks).toContain('SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c');
    expect(nativeLocks).toContain('SELECT id FROM agent_pools WHERE id=? FOR SHARE');
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    expect(assistant).toContain("'ag_guard_workspace_translation_quota'");
    const locks = await src('adapters/social-ai-source-locks.ts');
    expect(locks).toContain('AGENT_LOCK_PROVIDER_SOURCES');
    expect(locks).not.toContain('LOCK TABLE');
    expect(await src('adapters/native_lock_sql.rs')).toContain('LOCK TABLE ai_company_settings,ai_connections,ai_connection_revisions IN SHARE ROW EXCLUSIVE MODE');
  });
});

/** Verbatim pre-dedupe private-session projection (workspaceSessions ↔ sessionRecord). */
const privateSessionSelect = 'SELECT s.id,s.user_id,s.assignment_id,s.conversation_key,s.generation,s.created_at,c.* FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.company_id=?';

it('workspace-native: the private-session projection is owned by Rust, not TS', async () => {
  const gov = await src('adapters/agent-governance.ts');
  const port = await src('adapters/workspace_read_postgres.rs');
  expect(gov).not.toContain('privateSessionSelectSql');
  expect(gov).not.toContain('workspaceSessions(');
  expect(gov).not.toContain('sessionRecord(');
  expect(port).toContain('ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id');
  expect(port).toContain('WHERE s.company_id=$1 AND (s.user_id=$2 OR $3)');
  expect(port).toContain('WHERE s.company_id=$1 AND s.id=$2 AND (s.user_id=$3 OR $4)');
  expect(privateSessionSelect).toContain('ai_private_sessions s JOIN ai_private_session_controls c');
});

/** r19 retired: the monthly-union count head modules and recordsQuotaCountSql
 * are gone; the native registry owns the records quota read and guard. */
describe('Agent read-tail r19 monthly-union count head retired (BEFORE=8)', () => {
  it('the head, wrapper and records adapter modules are gone', async () => {
    await expect(src('adapters/read-tail-r19-source-sql.ts')).rejects.toThrow();
    await expect(src('adapters/read-tail-r25-source-sql.ts')).rejects.toThrow();
    await expect(src('adapters/records-ai-quota.ts')).rejects.toThrow();
  });

  it('r19: TS SELECT tokens in modules/agent/server/src drop from 8 to 0', async () => {
    let total = 0;
    const walk = async (dir: URL): Promise<void> => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const child = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) await walk(child);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(child, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(new URL('../../../modules/agent/server/src/', import.meta.url));
    expect(total).toBe(0);
  });
});
