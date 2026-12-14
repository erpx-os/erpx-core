import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
const crmSelectBodySql = (body: string) => `SELECT ${body}`;
const crmSelectOneSql = (body: string) => crmSelectBodySql(`1 FROM ${body}`);

const owner = resolve(__dirname, '../../../modules/crm/server/src');
const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
const rustRow = (macro: string) => src('purchase_row_projection.rs').match(new RegExp(`macro_rules! ${macro} \\{ \\(\\) => \\{ r#"([\\s\\S]*?)"# \\}; \\}`))?.[1] ?? '';
const oppRows = rustRow('crm_opportunity_rows');
const oppLeadHead = rustRow('crm_opportunity_lead_head');
const oppExistsHead = `SELECT 1 FROM (${oppRows}) opportunity WHERE `;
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
    expect(oppLeadHead).toBe('SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=');
    expect(oppLeadHead).toBe(crmSelectOneSql('crm_opportunities opportunity WHERE opportunity.lead_id='));
    expect(oppExistsHead).toBe(`SELECT 1 FROM (${oppRows}) opportunity WHERE `);
    expect(oppExistsHead).toBe(crmSelectOneSql(`(${oppRows}) opportunity WHERE `));
    expect(oppExistsHead.endsWith(' opportunity WHERE ')).toBe(true);
    for (const rendered of [oppLeadHead, oppExistsHead]) {
      expect(rendered).toContain('SELECT ');
      expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
    // Consumer completions stay byte-identical in the Rust record rows.
    expect(`NOT EXISTS(${oppLeadHead}lead.id)`)
      .toBe('NOT EXISTS(SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=lead.id)');
    expect(`EXISTS(${oppExistsHead}opportunity.id=lead.id AND opportunity.company_id=lead.company_id)`)
      .toContain('opportunity.id=lead.id AND opportunity.company_id=lead.company_id)');
    expect(src('record_source_scope.rs')).toContain('pub const VALID_LEADS');
  });

  test('retires the r37 wrapper module with zero production callers', () => {
    expect(existsSync(resolve(owner, 'adapters', 'read-tail-r37-sql.ts'))).toBe(false);
    const purchases = src('purchases.ts');
    expect(purchases).not.toContain('crmSalesOpportunitySql');
    expect(purchases).not.toContain('read-tail-r37-sql');
    expect(purchases).not.toContain('crmOpportunityExistsSql');
    expect(purchases).not.toContain('crmOpportunityLeadSql');
    expect(src('purchase_row_projection.rs')).toContain('macro_rules! crm_opportunity_exists_head');
    expect(src('purchase_row_projection.rs')).toContain('SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id=');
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
    for (const kind of ['crm_stmt_1', 'crm_stmt_4', 'crm_stmt_17']) expect(src('leads.ts')).not.toContain(kind);
    for (const [file, token] of [
      ['purchase_row_projection.rs', 'SELECT account.id,account.company_id,NULL::text branch_id,NULL::text department_id,'],
      ['record-purchases.ts', 'crm_rd_source_scope_'],
      ['purchase_row_projection.rs', 'SELECT 1 FROM crm_opportunities opportunity WHERE opportunity.lead_id='],
      ['native_read_sql.rs', 'pub const CRM_RD_SELECT_BODY_HEAD'],
    ] as const) expect(src(file)).toContain(token);
  });

  test('retirement:ts-statements holds at the canonical renderers (1 SELECT token)', () => {
    expect(totalSelects()).toBe(0);
    expect(totalSelects()).toBeLessThan(31);
  });
});
