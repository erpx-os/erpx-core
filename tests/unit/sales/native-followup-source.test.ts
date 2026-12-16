import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const crmRegistry = readFileSync(resolve(__dirname, '../../../modules/commerce/server/src/adapters/native_commerce_read_sql.rs'), 'utf8');
const crmCommerceOrderSources = /const SQL_CRM_ORDER_SOURCES: &str =\s*"([^"]*)";/.exec(crmRegistry)?.[1] ?? '';
const followupMetricPrefix='SELECT followup.*,actual.branch_id,actual.department_id,actual.kind order_kind';

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const financeRegistry = readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters/native_finance_read_sql.rs'), 'utf8');
const crmFinanceCustomerSources = /const SQL_FINANCE_RD_CRM_CUSTOMER_SOURCES: &str = r#"([^"]*)"#;/.exec(financeRegistry)?.[1] ?? '';
const purchases = read('followup-purchases.ts');
const transport = read('native-sales-read.ts');
const obligations = read('package-obligations.ts');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

/** Pre-cut rendered source reads, recomputed from owner-fixed CRM projections. */
const orders = `SELECT actual.*,jsonb_build_array(actual.id,actual.company_id,actual.branch_id,actual.department_id,actual.kind,actual.party_id,actual.currency) witness FROM (${crmCommerceOrderSources}) actual JOIN (${crmFinanceCustomerSources}) customer ON customer.id=actual.party_id AND customer.company_id=actual.company_id AND customer.kind='customer' WHERE actual.kind IN ('quote','sales')`;
const rows = `${followupMetricPrefix},jsonb_build_object('followup',jsonb_build_array(followup.id,followup.company_id,followup.order_id,followup.created_by),'order',actual.witness) witness FROM customer_followups followup JOIN (${orders}) actual ON actual.id=followup.order_id AND actual.company_id=followup.company_id`;
const tail = ' followup_source WHERE id=? AND company_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?)';
const followup = `SELECT id,company_id,branch_id,department_id,order_kind,witness::text witness,owner_id,due_date,status,version FROM (${rows})${tail}`;
const order = `SELECT id,company_id,branch_id,department_id,order_kind,witness::text witness,NULL::text owner_id,NULL::text due_date,NULL::text status,NULL::bigint version FROM (SELECT actual.*,actual.kind order_kind FROM (${orders}) actual)${tail}`;

const families = [
  ['followup', 'sales_rd_followup_source_followup', followup, '2d0c5dc88dae443e46e4b69f93030841ca94280049b76d57c81cd641f20b3b2f'],
  ['order', 'sales_rd_followup_source_order', order, 'afaf9a042df4f14a3e32856ac47f269bc9f76a99a8398d417ca9e34f6a1a305f'],
] as const;

describe('native Sales followup purchase source reads', () => {
  test.each(families)('%s source is byte-identical in the Rust registry', (_name, kind, sql, hash) => {
    expect((sql.match(/\?/g) ?? []).length).toBe(6);
    expect(sha(sql)).toBe(hash);
    const escaped = sql.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
    expect(registry).toContain(`"${kind}"`);
    expect(registry).toContain(`"${escaped}"`);
    expect(registry).toContain('bind_count: 6,');
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(sql.toUpperCase()).not.toContain(word);
  });

  test('TS adapter sends only bounded identities with no SQL mirror', () => {
    expect(transport).not.toContain('SALES_RD_FOLLOWUP_SOURCE_FOLLOWUP');
    expect(transport).not.toContain('SALES_RD_FOLLOWUP_SOURCE_ORDER');
    expect(purchases).toContain('const values=[target.id,actor.companyId,actor.branchId,actor.branchId,actor.departmentId,actor.departmentId];');
    expect(purchases).toContain("nativeSalesReadRows<Source>('sales_rd_followup_source_followup',values)");
    expect(purchases).toContain("nativeSalesReadRows<Source>('sales_rd_followup_source_order',values)");
    expect(purchases).not.toContain('witness::text witness,${target.kind');
    expect(purchases).not.toContain('const followupExists=');
  });

  test('r7-r17 generators and source locks stay untouched', () => {
    for (const literal of [
      'const orderDeliveryExistsSql=',
      'const commandAuditPrefixSql=',
      'const factKind=',
      'const scopedSource=',
      'const ecommerceOrderScope=',
    ]) expect(obligations).not.toContain(literal);
    expect(obligations).not.toContain('const allRows=');
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(purchases.match(/LOCK TABLE/g) ?? []).toHaveLength(0);
    expect(obligations).toContain("'sales_lock_package_obligations'");
  });
});
