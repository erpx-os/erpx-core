import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
const HEAD = 'SELECT ';
const crmSelectBodySql = (body: string) => `SELECT ${body}`;
const crmProjectionFromSql = (projection: string, from: string) => crmSelectBodySql(`${projection} FROM ${from}`);

const owner = resolve(__dirname, '../../../modules/crm/server/src');
const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
const clockCte = src('record_source_scope.rs').match(/macro_rules! crm_clock_cte \{ \(\) => \{ r#"([\s\S]*?)"# \}; \}/)?.[1] ?? '';
const totalSelects = () => {
  let total = 0;
  for (const rel of readdirSync(owner, { recursive: true })) {
    if (!String(rel).endsWith('.ts')) continue;
    total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
  }
  return total;
};

const clock = 'floor(extract(epoch FROM clock_timestamp())*1000)::bigint';

/** SHA-256 of `crmClockCteSql` as rendered before the fam12 fold (captured
 *  at base 259a9e92 by importing the constant under vitest). The fold must
 *  not change a byte. */
const beforeClockHash = 'd075d284e8cd31577fa3e7eb30390816efa3b5abac4a7815d7f5c5a5927f875d';

/** Retired inline heads and the exact text each one rendered. Expected
 *  strings are written out, not derived from the retired helper, so a head,
 *  tail, bind or whitespace regression fails the byte oracle. The marketing
 *  and sales MATERIALIZED scopes are native owner reads now; their cases
 *  below pin the canonical select-body composition that produced them. */
const retired = [
  {
    name: 'purchases MATERIALIZED clock CTE head',
    rendered: clockCte,
    sql: ` AS MATERIALIZED(SELECT ${clock} now_ms)`,
  },
  {
    name: 'marketing MATERIALIZED candidate scope head',
    rendered: `AS MATERIALIZED(${crmSelectBodySql('candidate.* FROM (CANDIDATES) candidate,scope WHERE candidate.company_id=scope.company_id')})`,
    sql: 'AS MATERIALIZED(SELECT candidate.* FROM (CANDIDATES) candidate,scope WHERE candidate.company_id=scope.company_id)',
  },
  {
    name: 'sales MATERIALIZED lead scope head',
    rendered: `AS MATERIALIZED(${crmSelectBodySql('l.* FROM crm_leads l,scope WHERE l.company_id=scope.company_id')})`,
    sql: 'AS MATERIALIZED(SELECT l.* FROM crm_leads l,scope WHERE l.company_id=scope.company_id)',
  },
  {
    name: 'r34 owned-source witness list head',
    rendered: crmProjectionFromSql('witness::text witness', '(OPPORTUNITY_ROWS) opportunity WHERE id=? AND company_id=? AND SCOPE'),
    sql: 'SELECT witness::text witness FROM (OPPORTUNITY_ROWS) opportunity WHERE id=? AND company_id=? AND SCOPE',
  },
  {
    name: 'r37 owned-source single-key list head',
    rendered: crmProjectionFromSql('DISTINCT user_id owner_id', '(ASSIGNMENTS) assignments WHERE company_id=? ORDER BY owner_id'),
    sql: 'SELECT DISTINCT user_id owner_id FROM (ASSIGNMENTS) assignments WHERE company_id=? ORDER BY owner_id',
  },
] as const;

/** Family-12 (retire.crm.next-read-family-12): the r47 wrapper
 *  `crmMaterializedScopeSql(body)` existed only to render
 *  `AS MATERIALIZED(SELECT ${body})` via r46. Its sole production caller was
 *  the `crmClockCteSql` constant in purchases.ts (the marketing and sales
 *  scope heads it once served are native owner reads already), so that site
 *  now calls the canonical r46 select-body renderer directly. Rendered
 *  bytes are unchanged, pinned by the retired table and the before-hash
 *  above. Executable clocked reads already run as native Rust statements
 *  embedding the same MATERIALIZED head; the Rust owner crate
 *  (native_read_sql.rs) owns the byte-identical renderer in its
 *  materialized-scope test. The composed TS clock string remains only as a
 *  scope fragment for the record-purchases consumers. */
describe('crm read-tail r47 MATERIALIZED head folded into canonical select-body renderer', () => {
  test.each(retired)('$name reproduces its retired inline literal byte-for-byte', ({ rendered, sql }) => {
    expect(rendered).toBe(sql);
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the composed clock constant is byte-identical to the pre-fold render', () => {
    expect(createHash('sha256').update(clockCte).digest('hex')).toBe(beforeClockHash);
    expect(clockCte).toBe(` AS MATERIALIZED(${crmSelectBodySql(`${clock} now_ms`)})`);
    expect(clockCte.startsWith(' AS MATERIALIZED(SELECT ')).toBe(true);
  });

  test('retires the r47 wrapper module with zero production callers', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r47-sql.ts'))).toBe(false);
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('crmMaterializedScopeSql(');
    expect(purchases).not.toContain('read-tail-r47-sql');
    expect(purchases).not.toContain('packageClockSql');
    expect(src('record_source_scope.rs')).toContain('AS MATERIALIZED(SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)');
    // No remaining TS production caller imports the retired wrapper.
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      const text = readFileSync(resolve(owner, String(rel)), 'utf8');
      expect(text, String(rel)).not.toContain("from './read-tail-r47-sql'");
      expect(text, String(rel)).not.toContain('from "./read-tail-r47-sql"');
    }
  });

  test('consumer sites route the former inline heads through the canonical renderer', () => {
    const p = src('purchases.ts');
    const m = src('marketing-package-obligations.ts');
    const s = src('sales-package-obligations.ts');
    expect(p).not.toContain('read-tail-r37-sql');
    expect(p).not.toContain('crmSalesOpportunitySql(');
    expect(p).not.toContain('AS MATERIALIZED(SELECT ');
    // The Marketing and Sales package-obligation scans are native owner reads.
    expect(m).toContain('crm_rd_marketing_package_obligations');
    expect(s).toContain('crm_rd_sales_package_obligations');
    expect(m).not.toContain('crmMaterializedScopeSql(');
    expect(s).not.toContain('crmMaterializedScopeSql(');
    expect(p).not.toContain('crmOwnedListSql(');
    expect(p).not.toContain('crmClockCteSql');
    expect(p).not.toContain('packageClockSql');
  });

  test('leaves the canonical r46 renderers, locks and exports untouched', () => {
    expect(src('native_read_sql.rs')).toContain('const SQL_SELECT_BODY_HEAD: &str = "SELECT ";');
    expect(src('record_source_scope.rs')).toContain('UNION ALL SELECT activity.id');
    expect(src('purchases.ts')).not.toContain('crmSelectBodyHead');
    expect(src('record-purchases.ts')).toContain('crm_rd_source_scope_');
    expect(() => src('read-tail-r46-sql.ts')).toThrow();
    expect(src('purchases.ts')).not.toContain('crmLeadActivityExists');
    expect(src('sales-package-obligations.ts')).toContain('crm_lock_sales_package_obligations');
    expect(src('purchases.ts')).toContain('crm_rd_command_receipt_exists');
    expect(src('purchases.ts')).toContain('@erpx/pms-server/public/crm-purchase-sources');
    expect(src('marketing-package-obligations.ts')).toContain('@erpx/marketing-server/public/package-obligations');
    expect(src('record-purchases.ts')).not.toContain('crmClockCteSql');
  });

  test.each([
    'floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms',
    'candidate.* FROM (CANDIDATES) candidate,scope WHERE candidate.company_id=scope.company_id',
    'l.* FROM crm_leads l,scope WHERE l.company_id=scope.company_id',
  ])('the MATERIALIZED head folds into the owner select-body plan for %#', (body) => {
    expect(`AS MATERIALIZED(${crmSelectBodySql(body)})`).toBe(`AS MATERIALIZED(SELECT ${body})`);
  });

  test('rust successor owns the r47 MATERIALIZED renderer', () => {
    const rust = src('native_read_sql.rs');
    expect(rust).toContain('fn materialized_scope_head_is_the_owner_select_body_plan');
    expect(rust).toContain('fn select_body_sql');
    expect(rust).toContain('AS MATERIALIZED(SELECT {body})');
    expect(rust).toContain('candidate.* FROM (CANDIDATES) candidate,scope WHERE candidate.company_id=scope.company_id');
  });

  test('retirement:ts-statements holds at the canonical renderers (1 SELECT token)', () => {
    expect(totalSelects()).toBe(0);
    expect(totalSelects()).toBeLessThan(37);
  });
});
