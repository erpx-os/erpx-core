import { describe, expect, it } from 'vitest';
import { createHash } from 'node:crypto';
import { readFile, readdir } from 'node:fs/promises';

const src = (name: string) =>
  readFile(new URL(`../../../modules/agent/server/src/${name}`, import.meta.url), 'utf8');

async function agentTsText(dir: URL): Promise<string> {
  let total = '';
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const child = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
    if (entry.isDirectory()) total += await agentTsText(child);
    else if (entry.name.endsWith('.ts')) total += await readFile(child, 'utf8');
  }
  return total;
}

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

/** Byte oracle captured from the pre-dedupe (4 call sites) home-name read. */
const oracle = {
  homeName: {
    sql: 'SELECT home_ai_name FROM ai_company_settings WHERE company_id=?',
    sha: 'a4e8fb9b47b9ba39a7ca543b1e4f71eb4da88a207118c1970f3abd3de26b1879',
    bytes: 63,
  },
};

describe('Agent read-tail r23 dedupe', () => {
  it('owns the home-name read byte-for-byte in the native registry', async () => {
    const registry = await src('adapters/native_read_sql.rs');
    expect(registry).toContain('AG_RD_HOME_AI_NAME');
    const { sql, sha: expectedSha, bytes } = oracle.homeName;
    expect(registry).toContain(sql);
    expect(Buffer.byteLength(sql, 'utf8')).toBe(bytes);
    expect(sha(sql)).toBe(expectedSha);
  });

  it('authors the ag_rd_home_ai_name kind once; home, text and agent readers delegate to it', async () => {
    const root = new URL('../../../modules/agent/server/src/', import.meta.url);
    const all = await agentTsText(root);
    expect(all.match(/ag_rd_home_ai_name/g)?.length).toBe(1);
    expect(await src('adapters/collaboration-home-sources.ts')).toContain("'ag_rd_home_ai_name'");
    for (const file of [
      'adapters/collaboration-text-sources.ts',
      'adapters/collaboration-agent-sources.ts',
    ]) {
      const text = await src(file);
      expect(text, file).toContain('homeAiName(db, companyId)');
      expect(text, file).not.toContain('ag_rd_home_ai_name');
    }
    const text = await src('adapters/collaboration-text-sources.ts');
    expect(text).toContain("'ag_rd_home_name_history_exists'");
  });

  it('retires the uncalled clearAuthorityAssertions repository method', async () => {
    expect(await src('application/assistant.ts')).not.toContain('clearAuthorityAssertions');
    expect(await src('adapters/workspace-assistant.ts')).not.toContain('clearAuthorityAssertions');
    const app = await src('application/assistant.ts');
    expect(app).toContain('clearReservationAssertions');
    expect(app).toContain('clearTranslationAssertions');
    expect(app).toContain('verifyAuthority');
  });

  it('KPI: TS SELECT tokens in modules/agent/server/src drop to 0 (noop sentinel retired)', async () => {
    expect(await agentSelectCount(new URL('../../../modules/agent/server/src/', import.meta.url))).toBe(0);
  });
});
