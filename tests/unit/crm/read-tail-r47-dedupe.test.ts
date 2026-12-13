import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { crmClockCteSql } from '../../../modules/crm/server/src/adapters/purchases';
import { crmProjectionFromSql, crmSelectBodySql } from '../../../modules/crm/server/src/adapters/read-tail-r46-sql';
import { crmMaterializedScopeSql } from '../../../modules/crm/server/src/adapters/read-tail-r47-sql';

const owner = resolve(__dirname, '../../../modules/crm/server/src');
const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
const totalSelects = () => {
  let total = 0;
  for (const rel of readdirSync(owner, { recursive: true })) {
    if (!String(rel).endsWith('.ts')) continue;
    total += readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
  }
  return total;
};

const clock = 'floor(extract(epoch FROM clock_timestamp())*1000)::bigint';

/** Retired inline heads and the exact text each one rendered at the r46
 *  AFTER=54 baseline. Expected strings are written out, not derived from the
 *  helper, so a head, tail, bind or whitespace regression fails the byte
 *  oracle. The renderers only move the shared MATERIALIZED CTE and owned-source
 *  SELECT/FROM/WHERE scaffolds; every body, ORDER tail and bind stays at its
 *  call site. */
const retired = [
  {
    name: 'purchases MATERIALIZED clock CTE head',
    rendered: crmClockCteSql,
    sql: ` AS MATERIALIZED(SELECT ${clock} now_ms)`,
  },
  {
    name: 'marketing MATERIALIZED candidate scope head',
    rendered: crmMaterializedScopeSql('candidate.* FROM (CANDIDATES) candidate,scope WHERE candidate.company_id=scope.company_id'),
    sql: 'AS MATERIALIZED(SELECT candidate.* FROM (CANDIDATES) candidate,scope WHERE candidate.company_id=scope.company_id)',
  },
  {
    name: 'sales MATERIALIZED lead scope head',
    rendered: crmMaterializedScopeSql('l.* FROM crm_leads l,scope WHERE l.company_id=scope.company_id'),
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

describe('crm read-tail r47 byte-identical MATERIALIZED and owned-source heads', () => {
  test.each(retired)('$name reproduces its retired inline literal byte-for-byte', ({ rendered, sql }) => {
    expect(rendered).toBe(sql);
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('the owner renderer owns no read token after the MATERIALIZED fold', () => {
    const helper = src('read-tail-r47-sql.ts');
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper.match(/crmMaterializedScopeSql =/g)).toHaveLength(1);
    expect(helper).not.toContain('crmOwnedListSql');
    expect(crmMaterializedScopeSql('now_ms')).toBe('AS MATERIALIZED(SELECT now_ms)');
    expect(crmProjectionFromSql('id', '(ROWS) actual WHERE id=? AND company_id=?')).toBe(
      'SELECT id FROM (ROWS) actual WHERE id=? AND company_id=?',
    );
  });

  test('consumer sites route their former inline heads through the two renderers', () => {
    const p = src('purchases.ts');
    const m = src('marketing-package-obligations.ts');
    const s = src('sales-package-obligations.ts');
    const r37 = src('read-tail-r37-sql.ts');
    expect(p).toContain('read-tail-r47-sql');
    expect(p).toContain('crmMaterializedScopeSql(');
    expect(p).not.toContain('AS MATERIALIZED(SELECT ');
    // The Marketing and Sales package-obligation scans are native owner reads.
    expect(m).toContain('crm_rd_marketing_package_obligations');
    expect(s).toContain('crm_rd_sales_package_obligations');
    expect(m).not.toContain('crmMaterializedScopeSql(');
    expect(s).not.toContain('crmMaterializedScopeSql(');
    expect(r37).not.toContain('crmOwnedListSql(');
    expect(r37).toContain('crmProjectionFromSql(');
    expect(p).toContain('export const crmClockCteSql=` ${crmMaterializedScopeSql(`${packageClockSql} now_ms`)}`;');
    expect((r37.match(/SELECT /g) ?? []).length).toBe(0);
  });

  test('leaves crmSelectOneSql/crmUnionAllSql/crmProjectionFromSql, locks and exports untouched', () => {
    expect(src('read-tail-r42-sql.ts')).toContain('export const crmSelectOneSql = (body: string) => `SELECT 1 FROM ${body}`');
    expect(src('read-tail-r44-sql.ts')).toContain('export const crmUnionAllSql = (body: string) => `UNION ALL ${crmSelectBodySql(body)}`');
    expect(src('read-tail-r46-sql.ts')).toContain('crmProjectionFromSql = (projection: string, from: string)');
    expect(src('read-tail-r46-sql.ts')).toContain('crmSelectBodySql(`${projection} FROM ${from}`)');
    expect(src('purchases.ts')).not.toContain('crmLeadActivityExists');
    expect(src('sales-package-obligations.ts')).toContain('crm_lock_sales_package_obligations');
    expect(src('purchases.ts')).toContain('crm_rd_command_receipt_exists');
    expect(src('purchases.ts')).toContain('@erpx/pms-server/public/crm-purchase-sources');
    expect(src('marketing-package-obligations.ts')).toContain('@erpx/marketing-server/public/package-obligations');
  });

  test.each([
    'floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms',
    'candidate.* FROM (CANDIDATES) candidate,scope WHERE candidate.company_id=scope.company_id',
    'l.* FROM crm_leads l,scope WHERE l.company_id=scope.company_id',
  ])('the MATERIALIZED head folds into the owner select-body plan for %#', (body) => {
    expect(crmMaterializedScopeSql(body)).toBe(`AS MATERIALIZED(${crmSelectBodySql(body)})`);
    expect(crmMaterializedScopeSql(body)).toBe(`AS MATERIALIZED(SELECT ${body})`);
  });

  test('retirement:ts-statements folds the MATERIALIZED head (37 -> 36)', () => {
    expect(totalSelects()).toBe(2);
    expect(totalSelects()).toBeLessThan(37);
  });
});
