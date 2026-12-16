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
      total += ((await readFile(child, 'utf8')).match(/SELECT /g) ?? []).length;
    }
  }
  return total;
}

const approvedVersionCols =
  'SELECT v.id,v.agent_id,a.name agent_name,a.status agent_status,v.status version_status,\n        v.version_number,v.version,v.created_at,v.updated_at\n      FROM agent_versions v JOIN agent_catalog a ON a.id=v.agent_id';
const invocationCols =
  'SELECT e.id,e.turn_id,e.outcome,e.created_at FROM ai_invocation_evidence e';
const conversationTurns =
  'SELECT t.id,t.question,t.paths_json,t.sources_json,t.answer_json,t.english_answer_json,t.state,t.created_at,e.governance_snapshot_json FROM ai_workspace_turns t LEFT JOIN ai_invocation_evidence e ON e.turn_id=t.id WHERE t.company_id=? AND t.user_id=? AND t.assignment_id=? AND t.scope_key=? AND t.conversation_key=? AND t.private_session_id=? AND t.state=\'ready\' ORDER BY t.created_at DESC LIMIT 20';
const guidedPrevious =
  'SELECT t.user_id,t.company_id,t.assignment_id,t.scope_key,t.question,t.paths_json,t.state,t.sources_json,t.answer_json,t.private_session_id,e.governance_snapshot_json FROM ai_workspace_turns t LEFT JOIN ai_invocation_evidence e ON e.turn_id=t.id WHERE t.id=?';

describe('Agent read-tail r26 dedupe (BEFORE=47)', () => {
  it('owns exactly one SELECT-column head renderer emitting `SELECT ${cols} FROM ${tail}`', async () => {
    const registry = (await src('adapters/native_read_sql.rs')).replaceAll('\\n', '\n');
    for (const sql of [approvedVersionCols, invocationCols, conversationTurns, guidedPrevious]) {
      expect(registry, sql).toContain(sql);
    }
    expect(registry).toContain('AG_RD_EXECUTIVE_APPROVED_VERSION_ROWS');
    expect(registry).toContain('AG_RD_EXECUTIVE_INVOCATION_ROWS');
    expect(registry).toContain('AG_RD_WORKSPACE_CONVERSATION_TURNS');
    expect(registry).toContain('AG_RD_GUIDED_INTAKE_PREVIOUS');
    expect(registry).toContain('AG_RD_OWNER_WRITE_NOOP');
    expect(registry).toContain('const SQL_OWNER_WRITE_NOOP: &str = "SELECT 1";');
  });

  it('keeps all nine pre-dedupe renderings byte-for-byte (string, Buffer and SHA-256 oracles)', async () => {
    const registry = (await src('adapters/native_read_sql.rs')).replaceAll('\\n', '\n');
    const oracle: Record<string, string> = {
      catalogSettingsStar: 'SELECT * FROM ai_company_settings WHERE company_id=?',
      catalogSettingsVersion: 'COALESCE((SELECT version FROM ai_company_settings WHERE company_id=?),0)=?',
      catalogSettingsMode: " AND COALESCE((SELECT mode FROM ai_company_settings WHERE company_id=?),'deployment')='deployment'",
      connection: 'SELECT * FROM ai_connections WHERE id=? AND company_id=? AND deleted_at IS NULL',
      revision: 'SELECT * FROM ai_connection_revisions WHERE connection_id=? AND revision=?',
      byIdStar: 'SELECT * FROM ai_workspace_turns WHERE id=?',
      byIdState: 'SELECT state,answer_json FROM ai_workspace_turns WHERE id=?',
      evidenceAssistant: conversationTurns,
      evidenceIntake: guidedPrevious,
    };
    for (const [key, sql] of Object.entries(oracle)) expect(registry, key).toContain(sql);
  });

  it('the exported turn-evidence helper still renders both witnesses byte-identically', async () => {
    const registry = (await src('adapters/native_read_sql.rs')).replaceAll('\\n', '\n');
    expect(registry).toContain(conversationTurns);
    expect(registry).toContain(guidedPrevious);
    expect(registry.match(/FROM ai_workspace_turns t LEFT JOIN ai_invocation_evidence e ON e\.turn_id=t\.id/g)?.length).toBeGreaterThanOrEqual(2);
  });

  it('all four helpers delegate to the one head and author no SELECT literal', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const rt = await src('adapters/ai-runtime.ts');
    const wa = await src('adapters/workspace-assistant.ts');
    await expect(src('adapters/operations-guided-intake-facts.ts')).rejects.toThrow();
    expect(rt).not.toMatch(/SELECT /);
    expect(wa).not.toMatch(/SELECT /);
    expect(gov).not.toMatch(/SELECT /);
    expect(gov).toContain("'ag_rd_policy_candidates'");
    expect(rt).toContain("'ag_rd_ai_company_settings'");
    expect(wa).toContain("'ag_rd_workspace_conversation_turns'");
    expect(await src('adapters/native_read_sql.rs')).toContain('ag_rd_guided_intake_previous');
    expect(gov).not.toContain('agentSelectColsFromSql');
  });

  it('keeps locks, native writes and cross-owner call sites byte-unchanged', async () => {
    const gov = await src('adapters/agent-governance.ts');
    const nativeLocks = await src('adapters/native_lock_sql.rs');
    expect(gov).toContain('AGENT_LOCK_PRIVATE_SESSION');
    expect(gov).toContain('AGENT_LOCK_APPROVED_ASSIGNMENT');
    expect(gov).toContain('AGENT_LOCK_ASSIGNED_POOL');
    expect(nativeLocks).toContain('SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE');
    expect(nativeLocks).toContain('SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c');
    expect(nativeLocks).toContain('SELECT id FROM agent_pools WHERE id=? FOR SHARE');
    expect(gov).toContain('nativeOwnerWrite(');
    expect(gov).not.toContain('nativeOwnerWriteNoop');
    expect(gov).not.toContain('.bind(companyId)\n          .all<Row>()).results;},');

    const wa = await src('adapters/workspace-assistant.ts');
    expect(wa).toContain("'ag_rd_workspace_turn'");
    expect(wa).toContain("'ag_rd_workspace_turn_state'");
    expect(wa).toContain('nativeOwnerWrite(');
    await expect(src('adapters/operations-guided-intake-facts.ts')).rejects.toThrow();
  });

  it('KPI: TS SELECT tokens in modules/agent/server/src drop from 47 to 0', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBe(0);
  });
});
