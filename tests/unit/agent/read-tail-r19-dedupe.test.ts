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

/** Byte oracle captured from the retired TypeScript hospitality projection
 * literal (16 quoted columns over the full turns table, no binds). */
const oracle = {
  turns: {
    sql: 'SELECT "id","company_id","user_id","assignment_id","scope_key","conversation_key","question","paths_json","sources_json","answer_json","state","error","created_at","updated_at","english_answer_json","private_session_id" FROM ai_workspace_turns',
    sha: '0c2dabaa2cf60f4fde83377657365a141b46061c9bdba2d46b796e30ce6cb462',
    bytes: 243,
  },
};

describe('Agent read-tail r19 hospitality projection (BEFORE=2)', () => {
  it('owns the closed turns projection byte-for-byte in the native registry', async () => {
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('AG_RD_HOSPITALITY_WORKSPACE_TURNS');
    expect(registry).toContain('ag_rd_hospitality_workspace_turns');
    const { sql, sha: expectedSha, bytes } = oracle.turns;
    expect(registry).toContain(sql);
    expect(Buffer.byteLength(sql, 'utf8')).toBe(bytes);
    expect(sha(sql)).toBe(expectedSha);
    const ownerRead = await src('public/owner_read.rs');
    expect(ownerRead).toContain('AG_RD_HOSPITALITY_WORKSPACE_TURNS');
  });

  it('retires the TypeScript hospitality surfaces to empty stubs', async () => {
    for (const file of [
      'adapters/hospitality-owner-projection-sources.ts',
      'public/hospitality-owner-projection-sources.ts',
    ]) {
      const text = await src(file);
      expect(text, file).not.toContain('FROM ai_workspace_turns');
      expect(text, file).not.toContain('hospitalityOwnerProjectionSources');
      expect(text, file).toContain('export {};');
    }
  });

  it('keeps the shared noop sentinel and native read transport byte-unchanged', async () => {
    const ownerWrite = await src('adapters/native-owner-write.ts');
    expect(ownerWrite).toContain('const nativeOwnerWriteNoopSql = "SELECT 1";');
    const read = await src('adapters/native-agent-read.ts');
    expect(read).toContain('nativeAgentReadPlan');
    expect(read).not.toMatch(/executeCommand\(/);
  });

  it('KPI: TS SELECT tokens in modules/agent/server/src drop from 2 to 1', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBe(1);
  });
});
