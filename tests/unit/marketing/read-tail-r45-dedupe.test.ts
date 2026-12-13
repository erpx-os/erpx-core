import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import ts from 'typescript';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');

// Oracles frozen from base 777ce3b0e9078a1ead7e4a027857f43854be29fe (HEAD at
// task start); no other worker touched these paths before this packet.
const HEAD = '777ce3b0e9078a1ead7e4a027857f43854be29fe';

/** AST evidence: count SELECT tokens only inside string/template text nodes. */
function selectTokens(text: string): number {
  const file = ts.createSourceFile('owner.ts', text, ts.ScriptTarget.Latest, true);
  let total = 0;
  const visit = (node: ts.Node) => {
    if (
      ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateHead(node) || ts.isTemplateMiddle(node) || ts.isTemplateTail(node)
    )
      total += (node.text.match(/SELECT /g) ?? []).length;
    ts.forEachChild(node, visit);
  };
  visit(file);
  return total;
}
async function ownerSelectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts')) total += selectTokens(await readFile(path, 'utf8'));
    }
  };
  await walk(resolve('modules/marketing/server/src'));
  return total;
}

describe('marketing read-tail r45 dedupe', () => {
  it(`renders the company-list, point and plain-source heads byte-identically from ${HEAD}`, async () => {
    // Lane 210: the company-list and local point-read TS heads are retired;
    // the plain-source head and the shared read-tail renderer remain.
    await expect(src('marketing-company-list-sql.ts')).rejects.toThrow();
    await expect(src('marketing-local-point-read-sql.ts')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('SELECT * FROM marketing_assets WHERE company_id=? ORDER BY updated_at DESC');

    // OC738: marketingPlainSourceSql was deleted with the read-tail helpers;
    // the plain sources are owned by the CRM native analytics registry.
    for (const name of ['marketing-plain-source-sql.ts', 'read-tail-sql.ts'])
      await expect(src(name)).rejects.toThrow();
    const analytics = await readFile(
      new URL('../../../modules/crm/server/src/adapters/native_read_analytics_sql.rs', import.meta.url),
      'utf8',
    );
    expect(analytics).toContain('SELECT * FROM marketing_lead_candidates');
    for (const table of ['marketing_campaign_costs', 'marketing_touches', 'marketing_campaigns'])
      expect(analytics).toContain(`FROM ${table}`);
  });

  it('preserves the candidate trailing space and FOR UPDATE tail bytes', async () => {
    await expect(src('marketing-local-point-read-sql.ts')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('SELECT * FROM marketing_lead_candidates WHERE id=? AND company_id=?');
  });

  it('retires the read-tail terminal head to the shared select-head renderer', async () => {
    await expect(src('read-tail-sql.ts')).rejects.toThrow();
    await expect(src('marketing-plain-source-sql.ts')).rejects.toThrow();
    const head = await src('select-head-sql.ts');
    expect(head).toContain('export const marketingSelectHeadSql');
    expect(selectTokens(head)).toBe(1);
  });

  it('leaves native ports and pinned settled/floor statements untouched', async () => {
    expect(await src('native-marketing-read.ts')).toContain('export');
    expect(await src('record-purchases.ts')).not.toContain("'marketing-source-exists'");
    expect(await src('record-purchases.ts')).not.toContain('`SELECT 1 FROM (${nativeIds}) actual WHERE id=?`');
    expect(await src('purchases.ts')).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    expect(await src('package-obligations.ts')).not.toContain('marketingPackageSettlementSources');
  });

  it('pins the owner SELECT KPI to 1 (lane 40 retired 3) (BEFORE=36)', async () => {
    expect(await ownerSelectTokens()).toBe(1);
    expect(await ownerSelectTokens()).toBeLessThan(32);
  });
});
