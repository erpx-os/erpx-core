import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);

const rows = 'TOUCH_ROWS';
const enforced =
  'SELECT touch.*,lead.branch_id,lead.department_id FROM (TOUCH_ROWS) touch JOIN crm_leads lead ON lead.id=touch.lead_id AND lead.company_id=touch.company_id';
const legacy =
  'SELECT touch.*,lead.branch_id,lead.department_id FROM marketing_touches touch JOIN crm_leads lead ON lead.id=touch.lead_id';

// OC738: the TS touch SQL helper was deleted; the CRM native analytics
// registry owns both touch projections and the TS consumer is binds-only.
describe('marketing analytics touch projection dedupe (retired to CRM native registry)', () => {
  it('retires the TS touch helper', async () => {
    await expect(readFile(adapter('analytics-touch-source-sql.ts'), 'utf8')).rejects.toThrow();
  });

  it('keeps both touch projections in the CRM registry and no inline literal in the consumer', async () => {
    const registry = await readFile(new URL('../../../modules/crm/server/src/adapters/native_read_analytics_sql.rs', import.meta.url), 'utf8');
    expect(registry).toContain(legacy);
    expect(registry).toContain('SELECT touch.*,lead.branch_id,lead.department_id FROM (SELECT touch.* FROM marketing_touches touch JOIN crm_leads lead ON lead.id=touch.lead_id AND lead.company_id=touch.company_id');
    const source = await readFile(adapter('analytics-sources.ts'), 'utf8');
    expect(source).toContain('export async function marketingAnalyticsSource');
    expect(source).not.toContain(legacy);
  });

  it('retirement:ts-statements stays strictly below the BEFORE=79 baseline', async () => {
    const files: string[] = [];
    const walk = async (dir: URL) => {
      for (const e of await (await import('node:fs/promises')).readdir(dir, { withFileTypes: true })) {
        const p = new URL(e.name + (e.isDirectory() ? '/' : ''), dir);
        if (e.isDirectory()) await walk(p);
        else if (e.name.endsWith('.ts')) files.push((await readFile(p, 'utf8')));
      }
    };
    await walk(new URL('../../../modules/marketing/server/src/', import.meta.url));
    const total = files.reduce((a, s) => a + (s.match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(79);
  });
});

describe('marketing materialized clock body dedupe', () => {
  const clock = '(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)';

  it('emits byte-identical clock bodies with each caller’s exact spacing', async () => {
    const { marketingClockBody } = await import(
      '../../../modules/marketing/server/src/adapters/materialized-clock-body-sql.ts'
    );
    expect(marketingClockBody('')).toBe(clock);
    expect(marketingClockBody(' ')).toBe(` ${clock}`);
  });

  it('keeps no inline clock literal in the consumers; the frame helper owns the clock body', async () => {
    const frame = await readFile(adapter('marketing-clocked-report-frame.ts'), 'utf8');
    expect(frame).toContain('export const marketingClockedReportFrameSql');
    for (const name of ['analytics-sources.ts', 'metric-purchases.ts', 'record-purchases.ts']) {
      const source = await readFile(adapter(name), 'utf8');
      expect(source).not.toContain('SELECT ${packageClockSql} now_ms');
      expect(source).not.toContain('packageClockSql,');
    }
    // analytics-sources is binds-only since the CRM registry cutover (OC738);
    // the purchase consumers still compose through the shared frame helper.
    expect(await readFile(adapter('analytics-sources.ts'), 'utf8')).not.toContain('marketingClockedReportFrameSql(');
    expect(await readFile(adapter('metric-purchases.ts'), 'utf8')).not.toContain('marketingClockedReportFrameSql(');
    expect(await readFile(adapter('metric-purchases.ts'), 'utf8')).toContain('nativeMarketingReadFirst');
    expect(await readFile(adapter('record-purchases.ts'), 'utf8')).toContain("marketingClockedReportFrameSql('marketing_clock','', ");
  });

  it('leaves native read mounts and locks untouched', async () => {
    const record = await readFile(adapter('record-purchases.ts'), 'utf8');
    expect(record).toContain("marketingSourceRowGuardSql('('+nativeIds+') native_marketing','native_marketing.id='+id)");
    // r68 plans the record-read point probe on the owner read port; its bytes
    // are pinned by the Rust registry and read-tail-r40-dedupe.test.ts.
    expect(record).not.toContain("SELECT kind FROM (${rows}) actual");
    expect(record).not.toContain("'marketing-record-point'");
    expect(record).not.toContain('marketingOwnerPointReadSql');
  });
});
