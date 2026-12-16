import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync } from 'node:fs';

const srcRoot = resolve(__dirname, '../../../modules/legal/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/legal/server/src/adapters/${name}`, import.meta.url), 'utf8');
const versionExists = (table: string) => `EXISTS(SELECT 1 FROM ${table} WHERE id=? AND version=?)`;

const tables = ['legal_authorities', 'legal_trust_material', 'legal_retention_policies'];

describe('legal read-tail r26 parameterized family dedupe', () => {
  it('keeps no definition, no prod caller (native guard reads own the assertions), and no inline literals', async () => {
    const [governance, trust, retention] = await Promise.all([
      src('legal/governance.ts'),
      src('legal/trust.ts'),
      src('legal/retention.ts'),
    ]);
    expect(existsSync(resolve(srcRoot, 'adapters/legal-read-tail-r26-sources.ts'))).toBe(false);
    expect(governance).toContain('legal_guard_authority_version');
    expect(governance).not.toContain('LEGAL_GUARD_AUTHORITY_VERSION');
    expect(trust).toContain('legal_guard_trust_version'); expect(trust).not.toContain('LEGAL_GUARD_TRUST_VERSION');
    expect(retention).toContain('legal_guard_retention_policy_version'); expect(retention).not.toContain('LEGAL_GUARD_RETENTION_POLICY_VERSION');
    for (const file of [governance, trust, retention]) {
      expect(file).not.toContain('legalVersionExistsSql');
      expect(file).not.toMatch(/EXISTS\(SELECT 1 FROM legal_\w+ WHERE id=\? AND version=\?\)/);
    }
  });

  it('leaves corpus/citation, locks and the r9/r16-r25 families untouched', async () => {
    const [corpus, citations, access] = await Promise.all([
      src('legal/law-corpus.ts'),
      src('legal/citations.ts'),
      src('legal/access.ts'),
    ]);
    expect(corpus).toContain("nativeLegalAuxiliaryRead<LawCorpusView>(a,'laws',ruleId)");
    expect(citations).toContain('export function legalCitation');
    expect(access).toContain('LEGAL_LOCK_COMPANY_ADVISORY');
  });

  it('retirement:ts-statements stays strictly below the recorded 251 r25 baseline', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT/g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBeLessThan(251);
    expect(total).toBeLessThanOrEqual(249);
  });
});
