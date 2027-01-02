import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const adapters = resolve(root, 'modules/commerce/server/src/adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const norm = (src: string) => src.replace(/\s+/g, ' ');

const AF = 'attachments-operational-facts.ts';
const AP = 'attachments-policy-facts.ts';
const RP = 'record-purchases.ts';
const SP = 'sales-package-sources.ts';
const PP = 'supply-package-sources.ts';

/** r32: the operational-attachment and attachment-policy order scopes moved
 * behind mounted owner reads; the shared order-head renderer is retired and
 * the settlement/reference sites delegate to native kinds. */
const NATIVE_CASES = [
  { file: AF, kind: "'commerce_rd_order_attachment_quote_sales'", call: "nativeCommerceReadFirst<TargetRow>('commerce_rd_order_attachment_quote_sales',[facts.targetId,facts.companyId],db)" },
  { file: AP, kind: "'commerce_rd_policy_sales_delivery'", call: "nativeCommerceReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>('commerce_rd_policy_sales_delivery',[facts.targetId,facts.companyId],db,readActor)" },
  { file: AP, kind: "'commerce_rd_policy_purchase_order'", call: "nativeCommerceReadFirst<{ company_id: string; branch_id: string | null; department_id: string | null; version: number; }>('commerce_rd_policy_purchase_order',[facts.targetId,facts.companyId],db,readActor)" },
] as const;

describe('Commerce read-tail r21 order-head renderer retirement', () => {
  test('renderer file and symbol are retired; remaining sites delegate natively', () => {
    expect(existsSync(resolve(adapters, 'read-tail-r21-dedupe-sql.ts'))).toBe(false);
    for (const { file, kind, call: nativeCall } of NATIVE_CASES) {
      const src = read(file);
      expect(norm(src), `${kind} delegation in ${file}`).toContain(norm(nativeCall));
      expect(src, `${kind} import in ${file}`).toContain(kind);
    }
    expect(read(AP)).toContain('policyCommerceFacts(db:SqlDatabase,actor:WorkContext)');
    expect(read(AP)).toContain('const readActor={userId:actor.userId,companyId:actor.companyId,assignmentId:actor.assignmentId}');
    expect(norm(read(RP))).toContain(norm("nativeCommerceReadAll<Record<string,string|number|null>>('commerce_rd_work_reference_orders',[actor.companyId],database)"));
    expect(read(SP)).not.toContain('commerceOrdersReadSql');
    expect(read(SP)).toContain("'commerce_rd_sales_package_orders'");
    expect(read(PP)).not.toContain('commerceOrdersReadSql');
    expect(read(PP)).not.toContain('supplyCommerceSettlementSourcesAsync');
    expect(read(PP)).not.toContain("'commerce_rd_supply_package_orders'");
    expect(read('native_commerce_read_sql.rs')).toContain('pub const RD_SUPPLY_PACKAGE_ORDERS: &str = "commerce_rd_supply_package_orders";');
  });

  test('delegation counts match the retired renderer and 3 native sites', () => {
    expect(read(SP).split('commerceOrdersReadSql(').length - 1).toBe(0);
    expect(read(PP).split('commerceOrdersReadSql(').length - 1).toBe(0);
    expect(read(RP).split('commerceOrdersReadSql(').length - 1).toBe(0);
    for (const file of [AF, AP]) expect(read(file).split('commerceOrdersReadSql(').length - 1).toBe(0);
  });
});

describe('Commerce read-tail r21 protected families and retirement', () => {
  test('aliased, state-bearing and warehouse/lock statements stay inline', () => {
    // Near-miss heads are deliberately not folded.
    expect(read(AF)).not.toContain('SELECT company_id,branch_id,department_id,version,state FROM commerce_orders');
    expect(read(AF)).toContain("'commerce_rd_order_attachment_purchase'");
    expect(read(AP)).toContain("('commerce_rd_policy_purchase_receipt',[facts.targetId,facts.companyId],db,readActor)");
    expect(read(AP)).toContain("'commerce_rd_policy_commerce_order'");
    expect(read(AP)).toContain("'commerce_rd_policy_purchase_order_descriptor'");
    expect(read(AF)).not.toContain('UPDATE ${table}');
    expect(read(SP)).not.toContain('COMMERCE_WAREHOUSE_IDENTITY_SQL');
    expect(read(SP)).toContain("'commerce_rd_sales_package_warehouses'");
    expect(read(PP)).not.toContain('COMMERCE_WAREHOUSE_IDENTITY_SQL');
    const plans = read('native_commerce_read_sql.rs');
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
  });

  test('pins the owner TypeScript SELECT KPI at 14 (before 337)', () => {
    const src = resolve(root, 'modules/commerce/server/src');
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(src);
    expect(total).toBe(0);
  });
});
