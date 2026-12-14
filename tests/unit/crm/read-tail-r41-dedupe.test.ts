import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const owner = resolve(__dirname, '../../../modules/crm/server/src');
const totalSelects = () => {
  let total = 0;
  for (const rel of readdirSync(owner, { recursive: true })) {
    if (!String(rel).endsWith('.ts')) continue;
    total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
  }
  return total;
};

/** wave16 lane273: crmScopedDescListSql retired with zero prod consumers; the
 * Rust owner registries own those reads. Pin symbol absence in TS. */
describe('crm read-tail r41 retired to Rust', () => {
  test('dead r40 symbol is absent from TS; Rust successor owns the reads', () => {
    expect(existsSync(resolve(owner, 'adapters/read-tail-r40-sql.ts'))).toBe(false);
    expect(readFileSync(resolve(owner, 'adapters/record-purchases.ts'), 'utf8')).not.toContain("`${head}lead.* FROM (${crmPurchaseLeadRows(head)})");
    expect(readFileSync(resolve(owner, 'adapters/record-purchases.ts'), 'utf8')).toContain('crm_rd_source_scope_');
    expect(readFileSync(resolve(owner, 'adapters/record_source_scope.rs'), 'utf8')).toContain('SELECT lead.* FROM (');
    expect(readFileSync(resolve(owner, 'adapters/metric-purchases.ts'), 'utf8')).not.toContain("crmSelectBodySql(`lead.* FROM crm_leads lead");
    expect(readFileSync(resolve(owner, 'adapters/native_read_records_sql.rs'), 'utf8')).toContain('crm_leads');
    expect(totalSelects()).toBe(0);
  });
});
