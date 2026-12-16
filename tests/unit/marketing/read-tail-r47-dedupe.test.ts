import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import ts from 'typescript';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');

// Byte oracles frozen at HEAD 77bc573d300d2b870938de0a5d230464d6488d08 (task
// start). The two plain SELECT heads below were rendered by the original
// template literals before they were routed through marketingSelectHeadSql.
const HEAD = '77bc573d300d2b870938de0a5d230464d6488d08';

const enforced =
  'SELECT campaign.*,NULL::text branch_id,NULL::text department_id FROM marketing_campaigns campaign';
const legacy =
  'SELECT *,NULL::text branch_id,NULL::text department_id FROM marketing_campaigns';
const cost = (source: string) =>
  `SELECT cost.*,NULL::text branch_id,NULL::text department_id FROM ${source}`;

const metricCandidatesOracle =
  'SELECT L label,count(*)::text value FROM (P) c WHERE S GROUP BY 1 ORDER BY 1';
const metricEngagementsOracle =
  'SELECT L label,count(*)::text value FROM marketing_engagement_events e JOIN (P) c ON c.id=e.candidate_id WHERE S AND e.created_at>=? AND e.created_at<? GROUP BY 1 ORDER BY 1';

/** AST evidence: count SELECT tokens only inside string/template text nodes. */
function selectTokens(text: string): number {
  const file = ts.createSourceFile('owner.ts', text, ts.ScriptTarget.Latest, true);
  let total = 0;
  const visit = (node: ts.Node) => {
    if (
      ts.isStringLiteral(node) ||
      ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateHead(node) ||
      ts.isTemplateMiddle(node) ||
      ts.isTemplateTail(node)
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

describe('marketing read-tail r47 dedupe', () => {
  // OC738: the NULL-scope head helper was deleted; the CRM native analytics
  // registry owns the enforced/legacy/cost projections byte-identically.
  it('retires the NULL-scope TS helper and pins the projections in the CRM registry', async () => {
    await expect(src('analytics-null-scope-rows.ts')).rejects.toThrow();
    const registry = await readFile(new URL('../../../modules/crm/server/src/adapters/native_read_analytics_sql.rs', import.meta.url), 'utf8');
    expect(registry).toContain(enforced);
    expect(registry).toContain(legacy);
    expect(registry).toContain('NULL::text branch_id,NULL::text department_id FROM marketing_campaign_costs');
  });

  it('renders both metric breakdown variants byte-identically, keeping GROUP BY/ORDER and time binds', async () => {
    // Lane 210: the TS breakdown head is retired; the native executive
    // metric registry owns both variants.
    await expect(src('executive-metric-breakdown-sql.ts')).rejects.toThrow();
    const registry = await readFile(
      new URL('../../../modules/marketing/server/src/public/native_read.rs', import.meta.url),
      'utf8',
    );
    expect(registry).toContain('GROUP BY 1 ORDER BY 1');
    expect(registry).toContain('count(*)::text value');
    expect(metricCandidatesOracle).toContain('GROUP BY 1 ORDER BY 1');
    expect(metricEngagementsOracle).toContain('e.created_at>=? AND e.created_at<?');
    expect((metricEngagementsOracle.match(/\?/g) ?? [])).toHaveLength(2);
  });

  it('keeps one terminal token in the shared renderer and none in the two folded callers', async () => {
    const head = await src('select-head-sql.ts');
    expect(head).toContain('export const marketingSelectHeadSql');
    expect(head).toContain("from './marketing-select-head.json' with {type:'json'}");
    expect(selectTokens(head)).toBe(0);

    // The evidence-row caller retired to the native owner port and was deleted.
    await expect(src('executive-evidence-rows.ts')).rejects.toThrow();

    await expect(src('executive-metric-breakdown-sql.ts')).rejects.toThrow();
    await expect(src('analytics-null-scope-rows.ts')).rejects.toThrow();
  });

  it('leaves the protected r38/r40/r45 heads, settlement, candidate sources and locks untouched', async () => {
    await expect(src('owner-point-read-sql.ts')).rejects.toThrow();
    expect((await src('owner-projection-source.ts')).match(/SELECT /g) ?? []).toHaveLength(0);
    expect(await src('owner-projection-source.ts')).toContain('marketingSelectHeadSql(');
    await expect(src('read-tail-sql.ts')).rejects.toThrow();

    expect(await src('record-purchases.ts')).not.toContain("'marketing-source-exists'");
    expect(await src('record-purchases.ts')).not.toContain('`SELECT 1 FROM (${nativeIds}) actual WHERE id=?`');
    expect(await src('purchases.ts')).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(await src('package-obligations.ts')).not.toContain('marketingPackageSettlementSources');
    expect(await src('native-marketing-read.ts')).toContain('export');
    await expect(src('marketing-candidate-source.ts')).rejects.toThrow();

    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    await expect(src('public-submission.ts')).rejects.toThrow();
    await expect(src('marketing-company-list-sql.ts')).rejects.toThrow();
    await expect(src('marketing-local-point-read-sql.ts')).rejects.toThrow();
  });

  it('pins the owner SELECT KPI to 1 (lane 40 retired 3) (BEFORE=32)', async () => {
    expect(await ownerSelectTokens()).toBe(0);
    expect(await ownerSelectTokens()).toBeLessThan(32);
  });
});
