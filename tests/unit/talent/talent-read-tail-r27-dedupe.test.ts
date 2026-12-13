import { existsSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const util = new URL('../../../modules/talent/server/src/adapters/talent-read-tail-r27-sources.ts', import.meta.url);
const obligations = new URL('../../../modules/talent/server/src/adapters/package-obligations.ts', import.meta.url);
const sensitive = new URL('../../../modules/files/server/src/adapters/attachments/sensitive-policy.ts', import.meta.url);
const registry = new URL('../../../modules/talent/server/src/adapters/native_talent_read_sql.rs', import.meta.url);
const srcDir = new URL('../../../modules/talent/server/src/', import.meta.url);

async function tsFiles(directory: URL): Promise<string[]> {
  const found: string[] = [];
  for (const entry of await readdir(directory, { withFileTypes: true })) {
    if (entry.isDirectory()) found.push(...await tsFiles(new URL(`${entry.name}/`, directory)));
    else if (entry.isFile() && entry.name.endsWith('.ts')) found.push(new URL(entry.name, directory).pathname);
  }
  return found;
}

describe('talent read-tail r27 version-guard family dedupe', () => {
  it('registers both sensitive version guards natively with three binds', async () => {
    const native = await readFile(registry, 'utf8');
    expect(native).toContain('pub const GD_SENSITIVE_CANDIDATE_VERSION: &str = "talent_gd_sensitive_candidate_version"');
    expect(native).toContain('EXISTS(SELECT 1 FROM talent_candidates WHERE id=? AND company_id=? AND version=?)');
    expect(native).toContain('pub const GD_SENSITIVE_OFFER_VERSION: &str = "talent_gd_sensitive_offer_version"');
    expect(native).toContain("talent_offers.status<>'accepted'");
    expect(native.match(/condition: "EXISTS\(SELECT 1 FROM talent_(candidates|offers) WHERE id=\? AND company_id=\? AND version=\?/g) ?? []).toHaveLength(2);
  });

  it('routes the sensitive version guard through the native guard transport', async () => {
    const text = await readFile(sensitive, 'utf8');
    expect(text.split('nativeTalentGuard(').length - 1).toBe(1);
    expect(text).toContain('targetType === "talent_offer"');
    expect(text).toContain('"talent_gd_sensitive_offer_version"');
    expect(text).toContain('"talent_gd_sensitive_candidate_version"');
    expect(text).toContain('[targetId, companyId, version]');
    expect(text).not.toContain('existsVersionRow');
    expect(text).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK TABLE|pg_advisory/i);
  });

  it('deletes the shared EXISTS prefix head; the native facts plan carries the copy', async () => {
    expect(existsSync(util)).toBe(false);
    const [text, native] = await Promise.all([readFile(obligations, 'utf8'), readFile(registry, 'utf8')]);
    expect(text).not.toContain('existsGuardPrefix');
    expect(text).not.toContain('existsRow');
    expect(text).not.toContain('talentPackageSettlementSources');
    expect(text).not.toContain('existsVersionRow');
    expect(native).toContain('pub const RD_PACKAGE_OBLIGATION_FACTS: &str = "talent_rd_package_obligation_facts"');
    expect(native).toContain("branch.id=r.branch_id AND branch.company_id=r.company_id AND branch.kind IN ('branch','headquarters')");
  });

  it('lowers the talent owner SELECT KPI strictly below BEFORE=47 to 0', async () => {
    let count = 0;
    for (const f of await tsFiles(srcDir)) count += (await readFile(f, 'utf8')).split('SELECT ').length - 1;
    expect(count).toBe(0);
    expect(count).toBeLessThan(40);
  });
});
