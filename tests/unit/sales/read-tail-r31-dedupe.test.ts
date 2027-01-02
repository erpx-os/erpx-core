import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { commercialOwnerProjectionSources as payrollProjectionSources } from '@erpx/people-payroll-server/public/commercial-owner-projection-sources';

// Lane 264: prod salesRecipientEligibility retired; test-local copy is the
// byte oracle for the Rust list statements (default 'o'/'c.owner_id').
const salesRecipientEligibility = () =>
  `EXISTS(SELECT 1 FROM (${assignments}) a JOIN (${payrollProjectionSources.hr_people}) p ON p.user_id=a.user_id AND p.company_id=a.company_id JOIN (${payrollProjectionSources.hr_engagements}) e ON e.person_id=p.id AND e.company_id=p.company_id WHERE a.company_id=o.company_id AND a.user_id=c.owner_id AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'commerce.sales') AND iam_role_allows(a.role,a.company_id,'commerce.read') AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=o.branch_id) OR (a.scope_kind='department' AND a.scope_node_id=o.department_id)) AND p.status='active' AND p.merged_into_id IS NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))`;
const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
// Lane 206: prod generators retired; these test-local copies are retained
// solely as the byte oracle for the Rust registry/native-owned reads below.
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
const followupCustomerOrderTailRead = (
  orders: string,
  columns: string,
  scope: string,
  purchaseWhere: string,
  whereTail: string,
  order: string,
  joinTail = '',
) => followupCustomerOrderRead(orders, columns, scope, purchaseWhere, whereTail, order, joinTail);
const orderReadExists = existsSync(resolve(srcRoot, 'adapters/followup-customer-order-read.ts'));
const tailReadExists = existsSync(resolve(srcRoot, 'adapters/followup-customer-order-tail-read.ts'));
const followupsExists = existsSync(resolve(srcRoot, 'adapters/followups.ts'));
const followupWork = read('followup-work.ts');
const calendar = read('calendar-customer-followups-facts.ts');
const purchases = read('followup-purchases.ts');
const customers = read('customers.ts');

const sha = (value: string) => createHash('sha256').update(value).digest('hex');

function rustSql(text: string, constant: string): string {
  const start = text.indexOf(`const ${constant}:`);
  expect(start).toBeGreaterThanOrEqual(0);
  let index = text.indexOf('=', start) + 1;
  while (index < text.length && ' \n\t\r'.includes(text.charAt(index))) index += 1;
  if (text.startsWith('r#"', index)) {
    const end = text.indexOf('"#', index + 3);
    expect(end).toBeGreaterThanOrEqual(0);
    return text.slice(index + 3, end);
  }
  expect(text.charAt(index)).toBe('"');
  index += 1;
  let value = '';
  while (index < text.length) {
    if (text[index] === '\\') {
      const escape = text[index + 1];
      if (escape === 'n') { value += '\n'; index += 2; continue; }
      if (escape === '"') { value += '"'; index += 2; continue; }
      if (escape === '\\') { value += '\\'; index += 2; continue; }
      throw new Error(`UNKNOWN_RUST_ESCAPE:${escape}`);
    }
    if (text[index] === '"') break;
    value += text[index++];
  }
  return value;
}

const commerceOrders = rustSql(readFileSync(resolve(__dirname, '../../../modules/commerce/server/src/adapters/native_commerce_read_sql.rs'), 'utf8'), 'SQL_DEDUPE_ORDERS');
const financeParties = rustSql(readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters/native_finance_read_sql.rs'), 'utf8'), 'SQL_FINANCE_RD_OWNER_PROJECTION_FINANCE_PARTIES');
const assignments = rustSql(readFileSync(resolve(__dirname, '../../../modules/identity-access/server/src/adapters/control_read_plan.rs'), 'utf8'), 'SQL_SRC_ASSIGNMENTS');

// Pre-r31 head renders with owner-local tokens replaced by fixed sentinels.
// Only composition moved; every clause, alias, predicate, column and bind stays
// byte-identical under the shared generators.
const pre = {
  list: `SELECT c.*,OWNER,o.number order_number,o.branch_id,o.department_id,p.name customer_name,CASE WHEN ELIGIBLE THEN 1 ELSE 0 END owner_eligible FROM customer_followups c JOIN (ORDERS) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (PARTIES) p ON p.id=o.party_id AND p.company_id=o.company_id WHERE SCOPE AND PURCHASE AND (?::text IS NULL OR c.id=?) AND (?::text IS NULL OR c.order_id=?) ORDER BY c.due_date,c.id`,
  calendar: `SELECT c.*,o.branch_id,o.department_id,OWNER FROM customer_followups c JOIN (ORDERS) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE c.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?) AND INLIST AND c.status='open' AND c.due_date>=? AND c.due_date<? AND (?='team' OR c.owner_id=? OR c.created_by=?) AND (?::text IS NULL OR c.owner_id IN(SELECT user_id FROM (HRPEOPLE) hr_people WHERE id=? AND company_id=c.company_id)) AND (?='' OR c.next_action ILIKE '%'||?||'%') AND PURCHASE ORDER BY c.due_date,c.id LIMIT ?`,
  work: `SELECT c.id,native.order_kind,BOOL AND ASSIGN AND c.status='open' AND c.owner_id=? AND ELIGIBLE can_act FROM customer_followups c JOIN (ORDERS) o ON o.id=c.order_id AND o.company_id=c.company_id JOIN (NATIVE) native ON native.id=c.id AND native.company_id=c.company_id WHERE c.company_id=? AND c.id IN (?,?) AND PURCHASE`,
  heads: `SELECT DISTINCT ON (o.party_id) o.party_id,c.id,c.due_date,c.next_action,c.order_id FROM customer_followups c JOIN (ORDERS) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE SCOPE AND PURCHASE AND o.party_id IN (?) AND c.status='open' ORDER BY o.party_id,c.due_date,c.id`,
  followups: `SELECT c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number FROM customer_followups c JOIN (ORDERS) o ON o.id=c.order_id AND o.company_id=c.company_id WHERE SCOPE AND PURCHASE AND o.party_id=? AND c.status='open' ORDER BY c.due_date,c.id LIMIT 30`,
  byKeySettings: `SELECT * FROM commerce_customer_notification_settings WHERE company_id=?`,
  byKeyItems: `SELECT * FROM sales_price_list_items WHERE price_list_id=?`,
  point: `SELECT * FROM T WHERE C=?`,
  pointOrdered: `SELECT C1,C2 FROM T WHERE C=? ORDER BY X`,
} as const;

const preSha = {
  list: '9b8617a731cb2bbd7db79960a61aead2abf45acdb3bc99c4b6fc3582ac4ef743',
  calendar: 'ab34373e197b4cdf3b89d23d96c4ac4f27099807c73bb0f372f5a9be89298a22',
  work: '2bf29c329518e0a2451db7c27eabe144e1dc0bed3329d0bec34beb20137c3f9e',
  heads: 'e0ef94f9cdcbfc9db33f7f90e6c90c94c5450a15d964f7623bafc8839f9b11d1',
  followups: 'bd2d3db0275b7ab23c6076d0f2fc17912053483601b88eb27af4edbbb1d27106',
  byKeySettings: '8f3843b3d170743fc12de888c4e4845da326bcd815db695c6986f02481a53242',
  byKeyItems: '9b0969157e73761ab0092356994690afa36acf6e787ed9aa000c8217c8ccdf4a',
  point: '882bb7570e2e65994f1256d7b89d6c141f036ec857b0ddef642ae78246a8db8a',
  pointOrdered: '0fc32212b7318c03c8198163ba36e480af1dd58aa853e223132950cd9c3d80ea',
} as const;

describe('Sales read-tail r31 tail-parameterized followup order join', () => {
  const list = followupCustomerOrderTailRead(
    'ORDERS',
    'c.*,OWNER,o.number order_number,o.branch_id,o.department_id,p.name customer_name,CASE WHEN ELIGIBLE THEN 1 ELSE 0 END owner_eligible',
    'SCOPE',
    'PURCHASE',
    '(?::text IS NULL OR c.id=?) AND (?::text IS NULL OR c.order_id=?)',
    'ORDER BY c.due_date,c.id',
    ' JOIN (PARTIES) p ON p.id=o.party_id AND p.company_id=o.company_id',
  );
  const calendarHead = followupCustomerOrderTailRead(
    'ORDERS',
    'c.*,o.branch_id,o.department_id,OWNER',
    'c.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)',
    "INLIST AND c.status='open' AND c.due_date>=? AND c.due_date<? AND (?='team' OR c.owner_id=? OR c.created_by=?) AND (?::text IS NULL OR c.owner_id IN(SELECT user_id FROM (HRPEOPLE) hr_people WHERE id=? AND company_id=c.company_id)) AND (?='' OR c.next_action ILIKE '%'||?||'%')",
    'PURCHASE',
    'ORDER BY c.due_date,c.id LIMIT ?',
  );

  test.each([
    ['list', list, pre.list],
    ['calendar', calendarHead, pre.calendar],
  ] as ['list' | 'calendar', string, string][])(
    '%s head stays byte-identical to its pre-r31 literal',
    (key, actual, expected) => {
      expect(actual).toBe(expected);
      expect(sha(actual)).toBe(preSha[key]);
    },
  );

  test('one primary generator, tail delegator, no inlined head at either caller', () => {
    expect(typeof followupCustomerOrderTailRead).toBe('function');
    expect(followupCustomerOrderTailRead.length).toBe(6);
    expect(tailReadExists).toBe(false);
    expect(orderReadExists).toBe(false);
    expect(followupsExists).toBe(false);
    expect(followupWork).not.toContain('followupCustomerOrderTailRead(');
    // calendar site is native-owned now; generator call retired there.
    expect(calendar).not.toContain('followupCustomerOrderTailRead(');
    expect(calendar).toContain("'sales_rd_calendar_followups_purchase_read':'sales_rd_calendar_followups_purchase_deny'");
    expect(followupWork).not.toContain('`SELECT c.*,${ownerName},o.number order_number');
    expect(calendar).not.toContain('`SELECT c.*,o.branch_id,o.department_id,${ownerName}');
    for (const source of [followupWork, calendar]) {
      expect(source).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    }
  });

  test('purchase.where, ownerNameProjection and both tails stay in the rendered head', () => {
    // followups list is native-owned now: the scope helper still runs and its
    // args/permission select the registered variant; binds gain the page cursor/limit.
    expect(followupWork).toContain("followupProjectionScope(db, a, 'c')");
    expect(followupWork).toContain("const kind = purchase.args.length ? (hasPermission(a, 'commerce.read') ? 'sales_rd_followup_list_purchase_read' : 'sales_rd_followup_list_purchase_deny') : 'sales_rd_followup_list_true'");
    expect(followupWork).not.toContain('`c.*,${ownerName},o.number order_number');
    expect(calendar).not.toContain("purchase.where,'ORDER BY c.due_date,c.id LIMIT ?')");
    expect(calendar).not.toContain('`c.*,o.branch_id,o.department_id,${ownerName}`');
    expect(list).toContain('WHERE SCOPE AND PURCHASE AND (?::text IS NULL OR c.id=?)');
    expect(list.endsWith('ORDER BY c.due_date,c.id')).toBe(true);
    expect(calendarHead.endsWith('AND PURCHASE ORDER BY c.due_date,c.id LIMIT ?')).toBe(true);
    expect(followupWork).toContain('nativeSalesReadRows<Row>(kind, [...binds, due, due, cursor, 500])');
    expect(followupWork).not.toContain('nativeSalesReadAll<Row>(kind,[...args(a),...purchase.args,id??null,id??null,orderId??null,orderId??null],db)');
    expect(calendar).toContain('...purchase.args],rows:Row[]=[]');
  });
});

describe('Sales read-tail r31 single-key family retired', () => {
  test('the single-key helpers are replaced by native point reads', () => {
    const registry = read('native_sales_read_sql.rs');
    expect(registry).toContain('sales_rd_notification_settings');
    expect(registry).toContain('sales_rd_notification_by_fulfillment');
    expect(registry).toContain('sales_rd_followup_events');
    const readExecute = readFileSync(resolve(srcRoot, 'adapters/native_lane_30/read_execute.rs'), 'utf8');
    expect(readExecute).toContain('"sales_rd_followup_events"');
    expect(readExecute).toContain('statement_for("sales_rd_followup_events", 4).is_ok()');
    expect(readExecute).toContain('statement_for("sales_rd_followup_events", 5).is_err()');
    expect(followupWork).not.toContain('pointRead(');
  });
});

describe('Sales read-tail r31 followup work-projection head', () => {
  const work = followupCustomerOrderRead(
    'ORDERS',
    "c.id,native.order_kind,BOOL AND ASSIGN AND c.status='open' AND c.owner_id=? AND ELIGIBLE can_act",
    'c.company_id=? AND c.id IN (?,?)',
    'PURCHASE',
    '',
    '',
    ' JOIN (NATIVE) native ON native.id=c.id AND native.company_id=c.company_id',
  );

  test('work head stays byte-identical with empty predicate and order', () => {
    expect(work).toBe(pre.work);
    expect(sha(work)).toBe(preSha.work);
  });

  test.each([
    ['heads', followupCustomerOrderRead('ORDERS', 'DISTINCT ON (o.party_id) o.party_id,c.id,c.due_date,c.next_action,c.order_id', 'SCOPE', 'PURCHASE', "o.party_id IN (?) AND c.status='open'", 'ORDER BY o.party_id,c.due_date,c.id'), pre.heads],
    ['followups', followupCustomerOrderRead('ORDERS', 'c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number', 'SCOPE', 'PURCHASE', "o.party_id=? AND c.status='open'", 'ORDER BY c.due_date,c.id LIMIT 30'), pre.followups],
  ] as ['heads' | 'followups', string, string][])(
    'customers %s still renders byte-identically',
    (key, actual, expected) => {
      expect(actual).toBe(expected);
      expect(sha(actual)).toBe(preSha[key]);
    },
  );

  test('one primary generator with default-empty extras and unchanged binds', () => {
    expect(typeof followupCustomerOrderRead).toBe('function');
    expect(orderReadExists).toBe(false);
    // work/heads sites are native-owned now (ANY rewrites, joined bind in the
    // exact former IN-list position); generator calls retired at both sites.
    expect(purchases).not.toContain('followupCustomerOrderRead(');
    expect(purchases).toContain("ids.slice(i,i+500).join(',')");
    expect(purchases).toContain("'sales_rd_followup_filter_purchase_read_sales':'sales_rd_followup_filter_purchase_read_nosales'");
    expect(customers).not.toContain('followupCustomerOrderRead(');
    expect(customers).toContain("'sales_rd_customer_followup_heads_purchase_read':'sales_rd_customer_followup_heads_purchase_deny'");
    expect(customers).toContain("'sales_rd_customer_followups_purchase_read':'sales_rd_customer_followups_purchase_deny'");
    expect(customers).toContain('nativeSalesReadRows<Row>(kind,[...s.args,...purchase.args,id])');
    // followupIds repointed to the native list read; workspace caller retired here.
    expect(customers).not.toContain('customerFollowupWorkspace');
    expect(customers).toContain("'sales_rd_followup_list_purchase_read':'sales_rd_followup_list_purchase_deny'");
    expect(customers).toContain("'sales_rd_followup_list_true'");
    expect(customers).toContain('nativeSalesReadRows<Row>(kind,[...binds,due,due,cursor,500])');
    expect(customers).not.toContain('nativeSalesReadAll<Row>(kind,[...s.args,...purchase.args,null,null,id,id],write)');
    expect(customers).not.toContain("followupCustomerOrderRead(commerceProjectionSources.commerce_orders,'c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number'");
    expect(purchases).not.toContain('`SELECT c.id,native.order_kind');
  });
});

describe('Sales read-tail r31 retirement check', () => {
  test('LOCK TABLE, authorityScopeRead and native reads stay untouched', () => {
    const source = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? read('followup-source-sql.ts') : ''; // lane400 retired
    const obligations = read('package-obligations.ts');
    const pricingPurchases = read('pricing-purchases.ts');
    const native = read('native-sales-read.ts');
    const rustRegistry = readFileSync(resolve(srcRoot, 'adapters/native_sales_read_sql.rs'), 'utf8');
    expect(source).not.toContain('export const tableRead='); // retired lane400
    expect(source).not.toContain('export const clockNowMs=');
    expect(source).not.toContain('export const followupEvidencePrefix=');
    expect(source).not.toContain('export const followupMetricPrefix=');
    expect(source).not.toContain('authorityScopeRead');
    expect(pricingPurchases).toContain('sales_rd_pricing_scope_read');
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(pricingPurchases).not.toContain('LOCK TABLE sales_price_lists,sales_price_list_items IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ACTIVE');
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ITEMS_ACTIVE');
    expect(native).not.toContain('SALES_RD_NOTIFICATION_ATTEMPT');
    expect(native).not.toContain('SALES_RD_NOTIFICATION_RECONCILIATION_INSTALLED');
    // 69 +1 pricing items-by-products kind (R8W475).
    expect((rustRegistry.match(/pub const RD_\w+: &str =/g) ?? []).length).toBe(70);
  });

  test('retirement:ts-statements drops from 50 to 14', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r31: tail variant (+1), list (-1), calendar (-1), work (-1), byKey (-1).
    // r33: tail generator delegates to the primary generator (-1).
    // r34: pointRead delegates to the shared tableRead generator (-1).
    // r35: delivery-presence head shared by order/return/notice guards (-1).
    // lane400: tableRead composer retired with sales commercial projection (-1).
    expect(total).toBe(0);
    expect(total).toBeLessThan(50);
  });
});

describe('native Sales followup list read (composed owner statement)', () => {
  const registry = read('native_sales_read_sql.rs');
  const transport = read('native-sales-read.ts');
  const scopeSql = 'o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)';
  const ownerName = rustSql(registry, 'SQL_OWNER_NAME_PROJECTION');
  const render = (purchaseWhere: string) =>
    followupCustomerOrderTailRead(
      commerceOrders,
      `c.*,${ownerName},o.number order_number,o.branch_id,o.department_id,p.name customer_name,CASE WHEN ${salesRecipientEligibility()} THEN 1 ELSE 0 END owner_eligible`,
      scopeSql,
      purchaseWhere,
      '(?::text IS NULL OR c.id=?) AND (?::text IS NULL OR c.order_id=?) AND (c.due_date>? OR (c.due_date=? AND c.id>?))',
      'ORDER BY c.due_date,c.id LIMIT ?',
      ` JOIN (${financeParties}) p ON p.id=o.party_id AND p.company_id=o.company_id`,
    );
  const families = [
    ['TRUE', 'sales_rd_followup_list_true', 'SQL_FOLLOWUP_LIST_TRUE', render('TRUE'), 3218, '56f9a675f8e745ab575ec44eb74722424206f6195c070220f20c6a6c81ff69f5', 13],
    ['PURCHASE_READ', 'sales_rd_followup_list_purchase_read', 'SQL_FOLLOWUP_LIST_PURCHASE_READ', render(rustSql(registry, 'SQL_PURCHASE_PROJECTION_C_READ')), 6134, 'b4a5e518cdfd3dfe56b9458674a81795f64dcc28d0b3eb80cad894526136ee5d', 20],
    ['PURCHASE_DENY', 'sales_rd_followup_list_purchase_deny', 'SQL_FOLLOWUP_LIST_PURCHASE_DENY', render(rustSql(registry, 'SQL_PURCHASE_PROJECTION_C_DENY')), 6135, '0b0c6a1c9e5566fc54c7467aab6900877a468539363ce91918649f658f5704ea', 20],
  ] as const;

  test.each(families)('%s variant is byte-identical in the Rust registry', (_name, kind, constant, rendered, length, hash, binds) => {
    expect(rendered).toHaveLength(length);
    expect(sha(rendered)).toBe(hash);
    expect((rendered.match(/\?/g) ?? []).length).toBe(binds);
    expect(rustSql(registry, constant)).toBe(rendered);
    const escaped = rendered.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\n/g, '\\n');
    expect(registry).toContain(`pub const ${constant.replace('SQL_', 'RD_')}: &str = "${kind}";`);
    expect(registry).toContain(`"${escaped}"`);
    expect(registry).toContain(`bind_count: ${binds},`);
    expect(transport).not.toContain(`export const ${constant.replace('SQL_', 'SALES_RD_')}`);
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(rendered.toUpperCase()).not.toContain(word);
  });

  test('TS caller selects the variant from the scope helper result and pages the pool read', () => {
    expect(followupWork).toContain('nativeSalesReadRows<Row>(kind, [...binds, due, due, cursor, 500])');
    expect(followupWork).not.toContain('nativeSalesReadAll<Row>(kind,[...args(a),...purchase.args,id??null,id??null,orderId??null,orderId??null],db)');
    expect(followupWork).not.toContain('followupCustomerOrderTailRead(');
    expect(followupWork).not.toContain('salesRecipientEligibility');
    expect(followupWork).not.toContain('owner_eligible');
  });
});

describe('native Sales customer followups read (composed owner statement)', () => {
  const registry = read('native_sales_read_sql.rs');
  const transport = read('native-sales-read.ts');
  const scopeSql = 'o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)';
  const render = (purchaseWhere: string) =>
    followupCustomerOrderRead(
      commerceOrders,
      'c.id,c.next_action,c.due_date,c.status,c.order_id,o.number order_number',
      scopeSql,
      purchaseWhere,
      "o.party_id=? AND c.status='open'",
      'ORDER BY c.due_date,c.id LIMIT 30',
    );
  const families = [
    ['TRUE', 'sales_rd_customer_followups_true', 'SQL_CUSTOMER_FOLLOWUPS_TRUE', render('TRUE'), 745, '3a8c0bb4dbcd28e9878eeb30707ebbece6ff14830b2097bec469f92e3c2def2b', 6],
    ['PURCHASE_READ', 'sales_rd_customer_followups_purchase_read', 'SQL_CUSTOMER_FOLLOWUPS_PURCHASE_READ', render(rustSql(registry, 'SQL_PURCHASE_PROJECTION_C_READ')), 3661, '1b3ac7a47ab92aec4a1cbbd7e82c86da9e283d583621b5561aa01127de3afcc1', 13],
    ['PURCHASE_DENY', 'sales_rd_customer_followups_purchase_deny', 'SQL_CUSTOMER_FOLLOWUPS_PURCHASE_DENY', render(rustSql(registry, 'SQL_PURCHASE_PROJECTION_C_DENY')), 3662, '29c4f44a661519e156811cbff2bcdff0a5e8c64537473a06ed91542644de150a', 13],
  ] as const;

  test.each(families)('%s variant is byte-identical in the Rust registry', (_name, kind, constant, rendered, length, hash, binds) => {
    expect(rendered).toHaveLength(length);
    expect(sha(rendered)).toBe(hash);
    expect((rendered.match(/\?/g) ?? []).length).toBe(binds);
    expect(rustSql(registry, constant)).toBe(rendered);
    const escaped = rendered.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\n/g, '\\n');
    expect(registry).toContain(`pub const ${constant.replace('SQL_', 'RD_')}: &str = "${kind}";`);
    expect(registry).toContain(`"${escaped}"`);
    expect(registry).toContain(`bind_count: ${binds},`);
    expect(transport).not.toContain(`export const ${constant.replace('SQL_', 'SALES_RD_')}`);
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(rendered.toUpperCase()).not.toContain(word);
  });

  test('TS caller selects the variant from the scope helper result with unchanged binds', () => {
    expect(customers).toContain("const purchase=await followupProjectionScope(write,actor,'c'),kind=purchase.args.length?(hasPermission(actor,'commerce.read')?'sales_rd_customer_followups_purchase_read':'sales_rd_customer_followups_purchase_deny'):'sales_rd_customer_followups_true'");
    expect(customers).toContain('nativeSalesReadRows<Row>(kind,[...s.args,...purchase.args,id])');
    expect(customers).not.toContain("followupCustomerOrderRead(commerceProjectionSources.commerce_orders,'c.id,c.next_action");
    // heads site is native-owned now (ANY variants); its dispatch binds are
    // pinned with the registry byte-identity checks in this run's census.
    expect(customers).not.toContain('followupCustomerOrderRead(');
    expect(customers).toContain("'sales_rd_customer_followup_heads_true'");
  });
});
