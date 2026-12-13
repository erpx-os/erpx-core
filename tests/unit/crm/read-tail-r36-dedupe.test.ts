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

/** wave16 lane273: the TS helper retired with zero prod consumers; the Rust
 * owner registry owns the SQL. Pin absence in TS and presence in Rust. */
describe('crm read-tail r36 retired to Rust', () => {
  test('TS helper and symbol are absent; Rust successor owns the read', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r36-sql.ts'))).toBe(false);
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      expect(readFileSync(resolve(owner, String(rel)), 'utf8'), String(rel)).not.toContain('crmOpportunitySourceAnchorSql');
    }
    expect(readFileSync(resolve(owner, 'adapters', 'native_read_records_sql.rs'), 'utf8')).toContain('opportunity.lead_id=lead.id');
    expect(totalSelects()).toBe(1);
  });
});
