import { describe, it, expect, vi } from 'vitest';
import { access, readFile, readdir } from 'node:fs/promises';
import { createHash } from 'node:crypto';

vi.mock('server-only', () => ({}));

const adapter = (name: string) =>
  new URL(`../../../modules/manage-erpx/server/src/adapters/${name}`, import.meta.url);
const srcDir = new URL('../../../modules/manage-erpx/server/src/', import.meta.url);
const sha256 = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

async function tsSources(dir: URL): Promise<string[]> {
  const out: string[] = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const url = new URL(`${entry.name}${entry.isDirectory() ? '/' : ''}`, dir);
    if (entry.isDirectory()) out.push(...(await tsSources(url)));
    else if (entry.name.endsWith('.ts')) out.push(await readFile(url, 'utf8'));
  }
  return out;
}

/** The retired 500-byte AI-usage UNION aggregate, now Rust-owned. */
const USAGE =
  'SELECT count(*) requests,sum(input_tokens) inputTokens,sum(output_tokens) outputTokens FROM (SELECT input_tokens,output_tokens FROM social_ai_usage WHERE company_id=? AND month=? UNION ALL SELECT input_tokens,output_tokens FROM (SELECT company_id,month,input_tokens,output_tokens FROM expense_ai_usage UNION ALL SELECT company_id,month,input_tokens,output_tokens FROM request_ai_usage UNION ALL SELECT company_id,month,input_tokens,output_tokens FROM finance_ai_usage) WHERE company_id=? AND month=?)';

describe('manage_erpx beta AI-usage fixed read native cutover (r7)', () => {
  it('owns the byte-identical UNION aggregate in the Rust read registry only', async () => {
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain(USAGE);
    expect(rust).toContain('ME_RD_BETA_AI_USAGE');
    expect(USAGE).toHaveLength(500);
    expect(sha256(USAGE)).toBe(
      'e24cb02fc44cc858c7c8e58e299e26c4a9bbb1dcb3be146681d67b76a89c26a2',
    );
    expect(USAGE.match(/\?/g)).toHaveLength(4);
  });

  it('keeps the caller bind order and shape through the native read transport', async () => {
    const api = await readFile(adapter('beta-api.ts'), 'utf8');
    expect(api).toContain(
      "nativeManageOwnerReadFirst<Record<string,unknown>>('manage_rd_beta_ai_usage',[companyId,month,companyId2,month2],db)",
    );
    expect(api).not.toContain('usageHeadSql');
    expect(api).not.toContain('aiUsageSource');
    expect(api).not.toMatch(/\.prepare\(/);
    await expect(access(adapter('usage-head-sql.ts'))).rejects.toThrow();
  });

  it('lowers the owner TS SELECT count from the recorded BEFORE=20 baseline to 0', async () => {
    const total = (await tsSources(srcDir)).join('\n').match(/SELECT /g)?.length ?? 0;
    expect(total).toBe(0);
    expect(total).toBeLessThan(20);
  });
});
