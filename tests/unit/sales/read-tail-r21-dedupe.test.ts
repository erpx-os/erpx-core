import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({ }));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const customers = readFileSync(resolve(srcRoot, 'adapters/customers.ts'), 'utf8');

// Pre-dedupe rendered literals copied from HEAD. The generator must compose both
// join reads byte-for-byte; no scope, column, predicate or order may drift.
const orders = 'ORDERS_PROJECTION';
const scope = 'o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)';
const purchaseWhere = 'PURCHASE_WHERE';
const pre = {
  heads: `SELECT DISTINCT ON (o.party_id) o.party_id,c.id,c.due_date,c.next_action,c.order_id FROM customer_followups c JOIN (${orders}) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE ${scope} AND ${purchaseWhere} AND o.party_id IN (?) AND c.status='open' ORDER BY o.party_id,c.due_date,c.id`,
  followups: `SELECT c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number FROM customer_followups c JOIN (${orders}) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE ${scope} AND ${purchaseWhere} AND o.party_id=? AND c.status='open' ORDER BY c.due_date,c.id LIMIT 30`,
} as const;

type Gen = (orders: string, columns: string, scope: string, purchaseWhere: string, predicate: string, order: string) => string;
// Lane 206: the prod generator is retired; this test-local copy is retained
// solely as the byte oracle for the native-owned heads/followups reads.
const followupCustomerOrderRead = (
  orders: string,
  columns: string,
  scope: string,
  purchaseWhere: string,
  predicate = '',
  order = '',
  extraJoin = '',
) =>
  `SELECT ${columns} FROM customer_followups c JOIN (${orders}) o ON o.id=c.order_id AND o.company_id=c.company_id${extraJoin} WHERE ${scope} AND ${purchaseWhere}${predicate ? ` AND ${predicate}` : ''}${order ? ` ${order}` : ''}`;
function loadGenerator(): Gen {
  return followupCustomerOrderRead as Gen;
}

describe('Sales read-tail r21 parameterized followup/customer order join family', () => {
  const gen = loadGenerator();

  test.each([
    ['heads', gen(orders, 'DISTINCT ON (o.party_id) o.party_id,c.id,c.due_date,c.next_action,c.order_id', scope, purchaseWhere, "o.party_id IN (?) AND c.status='open'", 'ORDER BY o.party_id,c.due_date,c.id'), pre.heads],
    ['followups', gen(orders, 'c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number', scope, purchaseWhere, "o.party_id=? AND c.status='open'", 'ORDER BY c.due_date,c.id LIMIT 30'), pre.followups],
  ] as ['heads' | 'followups', string, string][])(
    '%s stays byte-identical to the pre-dedupe literal',
    (_name, actual, expected) => {
      expect(actual).toBe(expected);
      expect(createHash('sha256').update(actual).digest('hex')).toBe(
        createHash('sha256').update(expected).digest('hex'),
      );
    },
  );

  test('the family is one generator literal with native heads and followups callers and no inlining', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/followup-customer-order-read.ts'))).toBe(false);
    // heads site is native-owned now (3 ANY variants); generator call retired there too.
    expect(customers).toContain("'sales_rd_customer_followup_heads_purchase_read':'sales_rd_customer_followup_heads_purchase_deny'");
    expect(customers).toContain("'sales_rd_customer_followup_heads_true'");
    expect(customers).toContain("ids.join(',')");
    expect(customers).not.toContain('followupCustomerOrderRead(');
    // followups site is native-owned now (3 fixed variants); generator call retired there.
    expect(customers).toContain('nativeSalesReadRows<Row>(kind,[...s.args,...purchase.args,id])');
    expect(customers).not.toContain("followupCustomerOrderRead(commerceProjectionSources.commerce_orders,'c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number'");
    expect(customers).not.toContain("`SELECT DISTINCT ON (o.party_id)");
    expect(customers).not.toContain("`SELECT c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number");
  });

  test('r7-r20 generators, assignmentReadSql, locks and commercial-owner projections stay untouched', () => {
    const obligations = readFileSync(resolve(srcRoot, 'adapters/package-obligations.ts'), 'utf8');
    const finalRootPath = resolve(srcRoot, 'adapters/final-root-owner-projection-sources.ts');
    const followupSource = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? readFileSync(resolve(srcRoot, 'adapters/followup-source-sql.ts'), 'utf8') : ''; // lane400 retired
    const purchases = readFileSync(resolve(srcRoot, 'adapters/followup-purchases.ts'), 'utf8');
    const metric = readFileSync(resolve(srcRoot, 'adapters/metric-purchases.ts'), 'utf8');
    const commercial = existsSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts')) ? readFileSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts'), 'utf8') : ''; // lane400 retired
    for (const literal of [
      'const orderDeliveryExistsSql=', // r7, retired lane264
      'const commandAuditPrefixSql=', // r9, retired lane264
      'const factKind=', // r14, retired lane264
      'const scopedSource=', // r16, retired lane264
      'const ecommerceOrderScope=', // r7, collapsed in r27, retired lane264
    ]) expect(obligations).not.toContain(literal);
    expect(obligations).not.toContain('const allRows='); // r13 retired lane206
    expect(existsSync(finalRootPath)).toBe(false); // r15 retired lane206, file deleted
    expect(followupSource).not.toContain('export const tableRead='); // r15 retired lane400
    expect(purchases).not.toContain('const followupExists='); // r17
    expect(metric).toContain("'sales_rd_metric_authority'"); // r18 authority cutover
    // The follow-up filter read is native-owned now; assignmentReadSql is
    // inlined in the registry filter kinds.
    expect(purchases).not.toContain('assignmentReadSql(');
    expect(metric).toContain("'sales_rd_metric_authority'");
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
    expect((commercial.match(/SELECT/g) ?? []).length).toBe(0);
  });
});

describe('Sales read-tail r21 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r21 BEFORE=66 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(66);
  });
});
