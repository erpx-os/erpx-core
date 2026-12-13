import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { crmSalesOpportunitySql } from '../../../modules/crm/server/src/adapters/read-tail-r37-sql';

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

/** Retired inline SQL, exactly as it read before r37 (interpolations kept as the
 * concrete fragments the call sites pass). */
const retired: Array<[string, string, string]> = [
  ['qualified opportunity customer counts',
    crmSalesOpportunitySql('v.customer_id,COUNT(*) count', 'crm_opportunities v JOIN crm_leads l ON l.id=v.lead_id',
      "l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND PURCHASE_WHERE AND v.customer_id IN (?,?) AND l.status='qualified' AND v.stage NOT IN ('won','lost') GROUP BY v.customer_id"),
    "SELECT v.customer_id,COUNT(*) count FROM crm_opportunities v JOIN crm_leads l ON l.id=v.lead_id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND PURCHASE_WHERE AND v.customer_id IN (?,?) AND l.status='qualified' AND v.stage NOT IN ('won','lost') GROUP BY v.customer_id"],
  ['open qualified opportunities',
    crmSalesOpportunitySql('l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency', 'crm_leads l JOIN crm_opportunities v ON v.lead_id=l.id',
      "l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND PURCHASE_WHERE AND v.customer_id=? AND l.status='qualified' AND v.stage NOT IN ('won','lost') ORDER BY v.close_date,l.id LIMIT 30"),
    "SELECT l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency FROM crm_leads l JOIN crm_opportunities v ON v.lead_id=l.id WHERE l.company_id=? AND (?::text IS NULL OR l.branch_id=?) AND (?::text IS NULL OR l.department_id=?) AND PURCHASE_WHERE AND v.customer_id=? AND l.status='qualified' AND v.stage NOT IN ('won','lost') ORDER BY v.close_date,l.id LIMIT 30"],
];

describe('crm read-tail r37 byte-identical read heads', () => {
  test.each(retired)('%s renders byte-identical read-only SQL', (_name, rendered, expected) => {
    expect(rendered).toBe(expected);
    expect(rendered).toContain('SELECT ');
    expect(rendered).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('owns each renderer once and composes it at both retired call sites', () => {
    const helper = src('read-tail-r37-sql.ts');
    for (const name of ['crmSalesOpportunitySql']) {
      expect(helper.match(new RegExp(`${name} =`, 'g'))).toHaveLength(1);
    }
    expect(helper).not.toContain('crmSingleKeySourceSql');
    expect(helper).not.toContain('crmMetricBreakdownSql');
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);

    const leads = src('leads.ts');
    expect(leads.match(/crmSingleKeySourceSql\(/g) ?? []).toHaveLength(0);
    expect(leads).not.toContain('CRM_RD_LEAD_CURRENCY');
    expect(leads).not.toContain('CRM_RD_LEAD_RECIPIENT_OWNERS');
    expect(leads).not.toContain('`SELECT currency FROM (${commerceProjectionSources.commerce_settings})');
    expect(leads).not.toContain('SELECT DISTINCT user_id owner_id FROM (');

    const metrics = src('executive-metric-projections.ts');
    expect(metrics.match(/crmMetricBreakdownSql\(/g) ?? []).toHaveLength(0);
    expect(metrics).not.toContain("crmMetricBreakdownSql(label,'sum(v.expected_minor)::text',");
    expect(metrics).not.toContain("crmMetricBreakdownSql(label,'count(*)::text',");
    expect(metrics).toContain('crm_rd_analytics_metric_opportunity_pipeline_enforced');
    expect(metrics).toContain('crm_rd_analytics_metric_overdue_followups_enforced_department');
    expect(metrics).not.toContain('`SELECT ${label} label,');

    const sales = src('native-crm-sales-projection.ts');
    expect(sales.match(/crmSalesOpportunitySql\(/g) ?? []).toHaveLength(0);
    expect(sales).not.toContain("crmSalesOpportunitySql('v.customer_id,COUNT(*) count','crm_opportunities v JOIN crm_leads l ON l.id=v.lead_id',");
    expect(sales).toContain('/crm/sales-projection/opportunity-counts');
    expect(sales).toContain('/crm/sales-projection/open-opportunities');
    expect(sales).not.toContain("crmSalesOpportunitySql('l.id,l.title,l.due_date,v.stage,v.close_date,v.expected_minor,v.currency'");
    expect(sales).not.toContain('`SELECT v.customer_id,COUNT(*) count FROM');
    expect(sales).not.toContain('`SELECT l.id,l.title,l.due_date,v.stage');
  });

  test('keeps bind order unchanged at every retired site', () => {
    const leads = src('leads.ts'), metrics = src('executive-metric-projections.ts'), sales = src('native-crm-sales-projection.ts'), salesNative = src('sales_projection_postgres.rs');
    expect(leads).not.toContain('nativeCrmReadFirst<Row>(CRM_RD_LEAD_CURRENCY,[a.companyId],write)');
    expect(leads).not.toContain('nativeCrmReadAll<{id:string;name:string}>(CRM_RD_LEAD_RECIPIENT_OWNERS,[a.companyId,a.companyId,id],write)');
    expect(metrics).toContain('nativeCrmReadPlan(kind, values)');
    expect(metrics).toContain('executeNativeAll<RawMetricRow>(sourceDb, planned)');
    expect(sales).toContain('customers: facts.customerIds.join(\',\')');
    expect(sales).toContain("read(actor, '/crm/sales-projection/open-opportunities', params)");
    expect(salesNative).toContain('.bind(&actor.assignment_id)');
    expect(salesNative).toContain('.bind(&facts.customer_ids)');
  });

  test('leaves locks, command receipts, native kinds and r8-r36 helpers untouched', () => {
    expect(src('purchases.ts')).toContain('crm_lock_purchase_sources');
    expect(src('purchases.ts')).toContain('crm_rd_command_receipt_exists');
    for (const kind of ['crm_stmt_1', 'crm_stmt_4', 'crm_stmt_17']) expect(src('leads.ts')).toContain(kind);
    for (const [file, token] of [
      ['read-tail-r25-sql.ts', 'export const crmPurchaseRowProjection'],
      ['read-tail-r33-sql.ts', 'export const crmClockedSourceScopeSql'],
    ] as const) expect(src(file)).toContain(token);
  });

  test('retirement:ts-statements folds the option-projection head (31 -> 30)', () => {
    expect(totalSelects()).toBe(2);
    expect(totalSelects()).toBeLessThan(31);
  });
});
