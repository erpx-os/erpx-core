import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { crmOpportunityExistsSql, crmOpportunityLeadSql, crmPurchaseOpportunityRows } from '../../../modules/crm/server/src/adapters/purchases';
import { crmSelectBodySql } from '../../../modules/crm/server/src/adapters/read-tail-r46-sql';
const crmSelectOneSql = (body: string) => crmSelectBodySql(`1 FROM ${body}`);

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

/** Family-10 (retire.crm.next-read-family-10): the r37 wrapper
 *  `crmSalesOpportunitySql(projection, from, tail)` existed only to render
 *  `SELECT ${projection} FROM ${from} WHERE ${tail}` via r46. Its sole
 *  production callers both passed projection `'1'` as prefix fragments for
 *  EXISTS / NOT EXISTS in record-purchases, so they now call the canonical
 *  r46 select-body renderer with a `1 FROM` prefix directly. Rendered bytes are unchanged:
 *  - exists: old `crmSalesOpportunitySql('1', "(${rows}) opportunity", '')`
 *    = `SELECT 1 FROM (${rows}) opportunity WHERE ` (trailing space kept,
 *    completed by `opportunity.id=lead.id ...` at the consumer).
 *  - lead: old `crmSalesOpportunitySql('1', 'crm_opportunities opportunity',
 *    'opportunity.lead_id=')` = `SELECT 1 FROM crm_opportunities
 *    opportunity WHERE opportunity.lead_id=` (completed by `lead.id`).
 *  The qualified/open Sales opportunity heads the wrapper once served are
 *  native Rust reads (sales_projection_postgres.rs); no TS caller remains. */
describe('crm read-tail r37 folded into canonical select-one renderer', () => {
  test('renders byte-identical opportunity probe fragments', () => {
    expect(crmOpportunityLeadSql).toBe('SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=');
    expect(crmOpportunityLeadSql).toBe(crmSelectOneSql('crm_opportunities opportunity WHERE opportunity.lead_id='));
    expect(crmOpportunityExistsSql).toBe(`SELECT 1 FROM (${crmPurchaseOpportunityRows}) opportunity WHERE `);
    expect(crmOpportunityExistsSql).toBe(crmSelectOneSql(`(${crmPurchaseOpportunityRows}) opportunity WHERE `));
    expect(crmOpportunityExistsSql.endsWith(' opportunity WHERE ')).toBe(true);
    for (const rendered of [crmOpportunityLeadSql, crmOpportunityExistsSql]) {
      expect(rendered).toContain('SELECT ');
      expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    // Consumer completions stay byte-identical in record-purchases.
    expect(`NOT EXISTS(${crmOpportunityLeadSql}lead.id)`)
      .toBe('NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id)');
    expect(`EXISTS(${crmOpportunityExistsSql}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`)
      .toContain('opportunity.id=lead.id AND opportunity.company_id=lead.company_id)');
  });

  test('retires the r37 wrapper module with zero production callers', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r37-sql.ts'))).toBe(false);
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('crmSalesOpportunitySql');
    expect(purchases).not.toContain('read-tail-r37-sql');
    expect(purchases).toContain("export const crmOpportunityExistsSql=crmSelectBodySql(`1 FROM (${crmPurchaseOpportunityRows}) opportunity WHERE `);");
    expect(purchases).toContain("export const crmOpportunityLeadSql=crmSelectBodySql('1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=');");
    expect(src('record-purchases.ts')).not.toContain('crmSalesOpportunitySql(');
    expect(src('native-crm-sales-projection.ts')).not.toContain('crmSalesOpportunitySql(');
  });

  test('keeps bind order and native Sales projection cuts unchanged', () => {
    const leads = src('leads.ts'), metrics = src('executive-metric-projections.ts'), sales = src('native-crm-sales-projection.ts'), salesNative = src('sales_projection_postgres.rs');
    expect(leads).not.toContain('CRM_RD_LEAD_CURRENCY');
    expect(metrics).toContain('nativeCrmReadPlan(kind, values)');
    expect(metrics).toContain('executeNativeAll<RawMetricRow>(sourceDb, planned)');
    expect(sales).toContain('customers: facts.customerIds.join(\',\')');
    expect(sales).toContain("read(actor, '/crm/sales-projection/open-opportunities', params)");
    expect(sales).toContain('/crm/sales-projection/opportunity-counts');
    expect(salesNative).toContain('.bind(&actor.assignment_id)');
    expect(salesNative).toContain('.bind(&facts.customer_ids)');
    expect(salesNative).toContain('COUNTS_SQL');
  });

  test('leaves locks, command receipts, native kinds and sibling helpers untouched', () => {
    expect(src('purchases.ts')).toContain('crm_lock_purchase_sources');
    expect(src('purchases.ts')).toContain('crm_rd_command_receipt_exists');
    for (const kind of ['crm_stmt_1', 'crm_stmt_4', 'crm_stmt_17']) expect(src('leads.ts')).toContain(kind);
    for (const [file, token] of [
      ['purchases.ts', "crmSelectBodySql('account.id,account.company_id,NULL::text branch_id,NULL::text department_id,')"],
      ['record-purchases.ts', '`EXISTS(WITH crm_clock${crmClockCteSql} ${crmSelectBodySql(`1 FROM (${recordRows}) crm_source CROSS JOIN crm_clock'],
      ['purchases.ts', "crmSelectBodySql('1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=')"],
      ['read-tail-r46-sql.ts', 'export const crmSelectBodySql'],
    ] as const) expect(src(file)).toContain(token);
  });

  test('retirement:ts-statements holds at the canonical renderers (1 SELECT token)', () => {
    expect(totalSelects()).toBe(1);
    expect(totalSelects()).toBeLessThan(31);
  });
});
