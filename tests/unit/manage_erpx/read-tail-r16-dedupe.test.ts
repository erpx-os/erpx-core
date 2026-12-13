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

const STORAGE_SQL = 'SELECT storage_bytes FROM beta_policy WHERE company_id=?';

describe('manage_erpx beta_policy Company-limit head family (r16)', () => {
  it('retires the TypeScript limit head; the Rust registry owns the literal', async () => {
    await expect(readFile(adapter('beta-policy-limit-sql.ts'), 'utf8')).rejects.toThrow();
    expect(STORAGE_SQL).toHaveLength(56);
    expect(sha256(STORAGE_SQL)).toBe('1259639e02eef5037214427f6bf6d9a448b6711fb1daaf5d9e0fd0acb83ff4f7');
    const rust = await readFile(adapter('native_owner_read_sql.rs'), 'utf8');
    expect(rust).toContain(`"${STORAGE_SQL}"`);
    expect(rust).toContain('ME_RD_BETA_POLICY_POINT_STORAGE');
  });

  it('keeps both fixed readers on the native kind with no TypeScript SQL', async () => {
    const attachments = await readFile(adapter('attachments-service-facts.ts'), 'utf8');
    expect(attachments).not.toContain('SELECT ');
    expect(attachments).not.toContain('betaPolicyLimitSql');
    expect(attachments).not.toContain('betaPolicyStorageBytesSql');
    expect(await readFile(adapter('legal-portal-storage-allowance.ts'), 'utf8')).toContain("'manage_rd_beta_policy_point_storage'");
    const allowance = await readFile(adapter('assistant_quota_sql.rs'), 'utf8');
    expect(allowance).toContain('COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=$1),100)');
    const storage = await readFile(adapter('storage_quota.rs'), 'utf8');
    expect(storage).toContain('SELECT storage_bytes FROM beta_policy WHERE company_id=$1');
    for (const removed of ['records-ai-limit-projection.ts', 'finance-ai-quota-sources.ts', 'document-page-storage-limit.ts'])
      await expect(readFile(adapter(removed), 'utf8')).rejects.toThrow();
  });

  it('retires the two owner locks and the fixed readers to their native kinds', async () => {
    const locks = await readFile(adapter('native_owner_lock_sql.rs'), 'utf8');
    expect(locks).toContain('LOCK TABLE beta_policy IN SHARE MODE');
    expect(locks).toContain('LOCK TABLE company_provisioning,company_provisioning_events IN SHARE ROW EXCLUSIVE MODE');
    for (const file of [
      'company-provisioning-attachment-read-sources.ts',
      'native-owner-write.ts',
    ]) {
      expect(await readFile(adapter(file), 'utf8')).not.toContain('LOCK TABLE');
    }
    await expect(access(adapter('legacy-license-access.ts'))).rejects.toThrow();
    const attachments = await readFile(adapter('attachments-service-facts.ts'), 'utf8');
    expect(attachments).toContain("'manage_rd_beta_policy_point_storage'");
    expect(attachments).not.toContain('ME_RD_BETA_POLICY_POINT_STORAGE');
    const allowance = await readFile(adapter('legal-portal-storage-allowance.ts'), 'utf8');
    expect(allowance).toContain("'manage_rd_beta_policy_point_storage'");
    expect(allowance).not.toContain('ME_RD_BETA_POLICY_POINT_STORAGE');
  });

  it('lowers the owner TS SELECT count from BEFORE=21 to 0', async () => {
    const total = (await tsSources(srcDir)).join('\n').match(/SELECT /g)?.length ?? 0;
    expect(total).toBe(0);
    expect(total).toBeLessThan(20);
  });
});
