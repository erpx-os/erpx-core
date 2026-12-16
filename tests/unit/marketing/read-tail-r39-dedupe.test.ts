import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFile(adapter(name), 'utf8');
const srcRoot = resolve('modules/marketing/server/src');

// Byte oracles captured from the three original readers before dedupe.
const enforced =
  'SELECT campaign.*,NULL::text branch_id,NULL::text department_id FROM marketing_campaigns campaign';
const legacy =
  'SELECT *,NULL::text branch_id,NULL::text department_id FROM marketing_campaigns';
const cost = (source: string) =>
  `SELECT cost.*,NULL::text branch_id,NULL::text department_id FROM ${source}`;

async function selectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts')) total += ((await readFile(path, 'utf8')).match(/SELECT /g) ?? []).length;
    }
  };
  await walk(srcRoot);
  return total;
}

describe('marketing NULL-scope analytics row-frame dedupe (r39)', () => {
  // OC738: the null-scope/campaign/cost TS helpers were deleted; the CRM
  // native analytics registry owns all three projections.
  it('retires the TS null-scope helpers and pins the projections in the CRM registry', async () => {
    for (const name of ['analytics-null-scope-rows.ts', 'analytics-campaign-source-sql.ts', 'analytics-cost-rows.ts'])
      await expect(src(name)).rejects.toThrow();
    const registry = await readFile(new URL('../../../modules/crm/server/src/adapters/native_read_analytics_sql.rs', import.meta.url), 'utf8');
    expect(registry).toContain(enforced);
    expect(registry).toContain(legacy);
    expect(registry).toContain('NULL::text branch_id,NULL::text department_id FROM marketing_campaign_costs');
    const head = await src('select-head-sql.ts');
    expect(head).toContain('export const marketingSelectHeadSql');
  });

  it('keeps the analytics-sources consumer binds-only after the CRM cutover', async () => {
    const analytics = await src('analytics-sources.ts');
    expect(analytics).toContain('export async function marketingAnalyticsSource');
    expect(analytics).not.toContain("from './analytics-cost-rows'");
    expect(analytics).not.toContain("from './analytics-campaign-source-sql'");
    expect(analytics).not.toContain('marketingAnalyticsCampaignSql(');
    expect(analytics).not.toContain('marketingAnalyticsCostRows(');
  });

  it('leaves locks, settlement receipts and native read ports untouched', async () => {
    expect(await src('public-form.ts')).toContain("nativeMarketingLock('marketing-lock-form-content'");
    await expect(src('public-submission.ts')).rejects.toThrow();
    const obligations = await src('package-obligations.ts');
    expect(obligations).toContain("nativeMarketingLock('marketing-lock-package-obligation'");
    const purchases = await src('purchases.ts');
    expect(purchases).toContain("nativeMarketingReadFirst<Record<string,unknown>>('command-receipt-prior'");
    expect(purchases).toContain("nativeMarketingLock('marketing-lock-purchase'");
    expect(await src('native-marketing-read.ts')).toContain('export');
    expect(await src('marketing.ts')).toContain('from "./native-marketing-read"');
  });

  it('retirement:ts-statements KPI is 1 (strictly below BEFORE=55; lane 40 retired 3)', async () => {
    // r42 merged the evidence-row tail (49 -> 48); r43 retires six source-row
    // guards, three actor-scope guards and one union frame (48 -> 38); r44
    // retires the EXISTS and point-existence heads (38 -> 36); r45 folds the
    // three read-tail heads into one renderer (36 -> 34); r46 folds two
    // byte-identical head pairs (34 -> 32); r47 folds three plain heads (32 -> 29);
    // r48 routes the two purchase witness heads through marketingSelectHeadSql (29 -> 27);
    // r49 folds the three parenthesized subquery heads (27 -> 24); r50 folds the
    // actor-scope assignment guard head (24 -> 23); lane 40 retired the
    // candidate-form-rows helper, campaign aggregate head (19 -> 17) and the
    // public-submission receipt literal (17 -> 16).
    expect(await selectTokens()).toBe(0);
  });
});
