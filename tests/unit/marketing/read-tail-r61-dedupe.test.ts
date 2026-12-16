import { describe, it, expect } from 'vitest';
import { readFile, readdir } from 'node:fs/promises';
import { resolve } from 'node:path';

const src = (name: string) =>
  readFile(new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url), 'utf8');

async function selectTokens(): Promise<number> {
  let total = 0;
  const walk = async (dir: string) => {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
      const path = resolve(dir, entry.name);
      if (entry.isDirectory()) await walk(path);
      else if (entry.name.endsWith('.ts'))
        total += ((await readFile(path, 'utf8')).match(/SELECT /g) ?? []).length;
    }
  };
  await walk(resolve('modules/marketing/server/src'));
  return total;
}

// OC738: the TS touch head helper was deleted; the CRM native analytics
// registry owns both touch projections (see analytics-touch-source-dedupe).
describe('marketing read-tail r61 analytics touch head cutover (retired)', () => {
  it('retires the TS touch helper and pins both projections in the CRM registry', async () => {
    await expect(src('analytics-touch-source-sql.ts')).rejects.toThrow();
    const registry = await readFile(new URL('../../../modules/crm/server/src/adapters/native_read_analytics_sql.rs', import.meta.url), 'utf8');
    expect(registry).toContain('SELECT touch.*,lead.branch_id,lead.department_id FROM marketing_touches touch JOIN crm_leads lead ON lead.id=touch.lead_id');
    expect(registry).toContain('SELECT touch.*,lead.branch_id,lead.department_id FROM (SELECT touch.* FROM marketing_touches touch JOIN crm_leads lead ON lead.id=touch.lead_id AND lead.company_id=touch.company_id');
    const consumer = await src('analytics-sources.ts');
    expect(consumer).toContain('export async function marketingAnalyticsSource');
    expect(consumer).not.toContain('marketingAnalyticsTouchSql(');
  });

  it('retirement:ts-statements stays strictly below BEFORE=9 at 7 after r62', async () => {
    expect(await selectTokens()).toBe(0);
  });
});
