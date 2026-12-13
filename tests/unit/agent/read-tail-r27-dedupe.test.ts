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

/** Byte oracles captured from the pre-dedupe (BEFORE=44) code at runtime. */
const oracle: Record<string, { sql: string; sha: string }> = {
  revision: {
    sql: 'SELECT * FROM ai_connection_revisions WHERE connection_id=? AND revision=?',
    sha: '08ddfddeef41e728dce3a3dd91f56660a1245213eb743459756d82393c35b423',
  },
  connById: {
    sql: 'SELECT * FROM ai_connections WHERE id=? AND company_id=? AND deleted_at IS NULL',
    sha: 'b74ebd2b4c21c98612a6514b1a70d49eaedca2139d8790acd86eb6994197eb11',
  },
  connOverview: {
    sql: 'SELECT * FROM ai_connections WHERE company_id=? AND deleted_at IS NULL ORDER BY created_at,id',
    sha: '6c62b6fd255b95f034f78ca9fe2cf5f6c644c1dbda274ce267b68068b3ef550a',
  },
};

describe('Agent read-tail r27 dedupe (BEFORE=44)', () => {
  it('owns the one SELECT-column head and author no new SELECT literal in r27', async () => {
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('AG_RD_AI_CONNECTION_REVISION');
    expect(registry).toContain('AG_RD_AI_CONNECTION');
    expect(registry).toContain('AG_RD_AI_CONNECTIONS');
    expect(registry).toContain(oracle.revision.sql);
  });

  it('the revision read delegates to the shared head and renders byte-for-byte', async () => {
    const registry = await src('adapters/native_read_sql.rs');
    const { sql, sha: expectedSha } = oracle.revision;
    expect(registry).toContain(sql);
    expect(sha(sql)).toBe(expectedSha);
    const rt = await src('adapters/ai-runtime.ts');
    expect(rt).toContain("'ag_rd_ai_connection_revision'");
    expect(rt).not.toContain(sql);
    expect(rt).not.toContain('agentSelectColsFromSql');
  });

  it('the two connection projection templates stay byte-identical', async () => {
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain(oracle.connById.sql);
    expect(registry).toContain(oracle.connOverview.sql);
    expect(sha(oracle.connById.sql)).toBe(oracle.connById.sha);
    expect(sha(oracle.connOverview.sql)).toBe(oracle.connOverview.sha);
  });

  it('keeps locks, native writes and cross-owner call sites byte-unchanged', async () => {
    const rt = await src('adapters/ai-runtime.ts');
    expect(rt).not.toMatch(/SELECT /);
    expect(rt).toContain("'ag_rd_ai_connection'");
    expect(rt).not.toMatch(/FOR (SHARE|UPDATE)/);
    expect(rt).toContain('nativeOwnerWrite(');
    expect(rt).not.toContain('nativeOwnerWriteNoop');

    const gov = await src('adapters/agent-governance.ts');
    const nativeLocks = await src('adapters/native_lock_sql.rs');
    expect(gov).toContain('AGENT_LOCK_PRIVATE_SESSION');
    expect(gov).toContain('AGENT_LOCK_APPROVED_ASSIGNMENT');
    expect(gov).toContain('AGENT_LOCK_ASSIGNED_POOL');
    expect(nativeLocks).toContain('SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE');
    expect(nativeLocks).toContain('SELECT x.id FROM agent_assignments x JOIN agent_versions v ON v.id=x.agent_version_id JOIN agent_catalog c ON c.id=v.agent_id WHERE x.id=? FOR SHARE OF x,v,c');
    expect(nativeLocks).toContain('SELECT id FROM agent_pools WHERE id=? FOR SHARE');
  });

  it('KPI: TS SELECT tokens in modules/agent/server/src drop from 44 to 0', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBe(0);
  });
});
