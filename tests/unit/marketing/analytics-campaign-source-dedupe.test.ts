import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';

const adapter = (name: string) =>
  new URL(`../../../modules/marketing/server/src/adapters/${name}`, import.meta.url);

const enforced =
  'SELECT campaign.*,NULL::text branch_id,NULL::text department_id FROM marketing_campaigns campaign';
const legacy =
  'SELECT *,NULL::text branch_id,NULL::text department_id FROM marketing_campaigns';

// OC738: the TS campaign/null-scope SQL helpers were deleted; the CRM native
// analytics registry owns both projections and the TS consumer is binds-only.
describe('marketing analytics campaign projection dedupe (retired to CRM native registry)', () => {
  it('retires the TS campaign and null-scope helpers', async () => {
    await expect(readFile(adapter('analytics-campaign-source-sql.ts'), 'utf8')).rejects.toThrow();
    await expect(readFile(adapter('analytics-null-scope-rows.ts'), 'utf8')).rejects.toThrow();
  });

  it('keeps both campaign projections in the CRM registry and no inline literal in the consumer', async () => {
    const registry = await readFile(new URL('../../../modules/crm/server/src/adapters/native_read_analytics_sql.rs', import.meta.url), 'utf8');
    expect(registry).toContain(enforced);
    expect(registry).toContain(legacy);
    const source = await readFile(adapter('analytics-sources.ts'), 'utf8');
    expect(source).toContain('export async function marketingAnalyticsSource');
    expect(source).not.toContain(enforced);
    expect(source).not.toContain(legacy);
  });

});
