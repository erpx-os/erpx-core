import { describe, expect, it } from 'vitest';
import { createHash } from 'node:crypto';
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

const sha = (value: string) => createHash('sha256').update(Buffer.from(value, 'utf8')).digest('hex');

/** Byte oracle captured from the pre-dedupe (BEFORE=43) literal in
 * `agent-governance.ts` > `latestPrivateSession`. */
const oracle = {
  latest: {
    sql: 'SELECT s.id,s.generation,c.status,c.expires_at FROM ai_private_sessions s JOIN ai_private_session_controls c ON c.session_id=s.id WHERE s.company_id=? AND s.user_id=? AND s.assignment_id=? AND s.scope_key=? AND s.conversation_key=? ORDER BY s.generation DESC LIMIT 1',
    sha: '445a968be548d5b203686e31336015c0d91a73c74f142a928f48b54f8a1ac279',
    bytes: 266,
  },
};

describe('Agent read-tail r28 dedupe (BEFORE=43)', () => {
  it('owns the one SELECT-column head and renders the private-session witness byte-for-byte', async () => {
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('AG_RD_LATEST_PRIVATE_SESSION');
    const { sql, sha: expectedSha, bytes } = oracle.latest;
    expect(registry).toContain(sql);
    expect(Buffer.byteLength(sql, 'utf8')).toBe(bytes);
    expect(sha(sql)).toBe(expectedSha);
  });

  it('latestPrivateSession delegates to the shared head and authors no residual literal', async () => {
    const gov = await src('adapters/agent-governance.ts');
    expect(gov).toContain("'ag_rd_latest_private_session'");
    expect(gov).not.toMatch(/SELECT s\.id,s\.generation,c\.status,c\.expires_at/);
    expect(gov).not.toContain('.bind(companyId,userId,assignmentId,scopeKey,conversationKey)');
  });

  it('keeps pinned heads, locks, native writes and cross-owner call sites byte-unchanged', async () => {
    const gov = await src('adapters/agent-governance.ts');
    expect(gov).not.toContain('agentPoolMemberAccessSql');
    expect(gov).not.toContain('privateSessionSelectSql');
    expect(gov).not.toContain('agentCompanyListSql');
    expect(gov).not.toContain('agentPoolChildListSql');
    expect(gov).not.toContain('agentCatalogListSql');
    expect(gov).toContain("'ag_guard_private_session'");
    const nativeLocks = await src('adapters/native_lock_sql.rs');
    expect(gov).toContain('AGENT_LOCK_PRIVATE_SESSION');
    expect(gov).toContain('AGENT_LOCK_APPROVED_ASSIGNMENT');
    expect(gov).toContain('AGENT_LOCK_ASSIGNED_POOL');
    expect(nativeLocks).toContain('SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE');
    expect(nativeLocks).toContain('SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c');
    expect(nativeLocks).toContain('SELECT id FROM agent_pools WHERE id=? FOR SHARE');
    expect(gov).toContain('nativeOwnerWrite(');
    expect(gov).not.toContain('nativeOwnerWriteNoop');
  });

  it('KPI: TS SELECT tokens in modules/agent/server/src drop from 43 to 0', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBe(0);
  });
});
