import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const purchases = read('followup-purchases.ts');
const transport = read('native-sales-read.ts');
const obligations = read('package-obligations.ts');

function rustSql(constant: string): string {
  const marker = `const ${constant}: &str = "`;
  const at = registry.indexOf(marker);
  expect(at).toBeGreaterThanOrEqual(0);
  const end = registry.indexOf('";', at + marker.length);
  expect(end).toBeGreaterThan(at);
  return registry.slice(at + marker.length, end).replace(/\\n/g, '\n').replace(/\\"/g, '"');
}

const families = [
  ['C_READ', 'SQL_PURCHASE_PROJECTION_C_READ', 'sales_rd_purchase_projection_c_read', 2920, 'ee05d2e644d2e48a8f3bb15a1e79d49862da63c0493af1ecbc1ede09ed25280b'],
  ['C_DENY', 'SQL_PURCHASE_PROJECTION_C_DENY', 'sales_rd_purchase_projection_c_deny', 2921, 'a6040668166b999b2507e071e6b6c47defd2a565de5a553f073212432f820dcb'],
  ['FP_READ', 'SQL_PURCHASE_PROJECTION_FP_READ', 'sales_rd_purchase_projection_fp_read', 2956, 'b8322970d8d850085116ba9e937902e4000c884dce0bdf95a80cf53cf2bcc77e'],
  ['FP_DENY', 'SQL_PURCHASE_PROJECTION_FP_DENY', 'sales_rd_purchase_projection_fp_deny', 2957, '135ea23eb2f899381ac5333ec3c52a7817ed6e8217acef4f11eb90e43dcd0de3'],
] as const;

describe('native Sales followup purchase projection', () => {
  test.each(families)('%s statement is byte-identical and allow-listed', (_name, constant, kind, length, hash) => {
    const sql = rustSql(constant);
    expect(sql).toHaveLength(length);
    expect(createHash('sha256').update(sql).digest('hex')).toBe(hash);
    expect((sql.match(/\?/g) ?? []).length).toBe(7);
    expect(sql).toContain('CROSS JOIN followup_clock WHERE followup_native.id=');
    expect(registry).toContain(`"${kind}"`);
    expect(registry).toContain('bind_count: 0,');
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(sql.toUpperCase()).not.toContain(word);
  });

  test('TS selects the owner kind by alias and permission with unchanged binds', () => {
    for (const kind of families) expect(transport).not.toContain(`export const ${kind[1].replace('SQL_', 'SALES_RD_')}`);
    expect(purchases).not.toContain("const read=hasPermission(actor,'commerce.read');");
    expect(purchases).not.toContain("alias==='c'");
    expect(purchases).toContain('const where=(await nativeSalesPlan(kind,[])).sql;');
    expect(purchases).toContain('args:[actor.branchId,actor.branchId,actor.departmentId,actor.departmentId,actor.assignmentId,actor.userId,actor.role]');
    expect(purchases).not.toContain('WITH followup_clock AS MATERIALIZED');
    expect(purchases).not.toContain('purchasedCapabilityPredicate');
    // The follow-up filter read is native-owned now (assignment + eligibility
    // fragments inlined in the registry kinds); dispatch selects by permission.
    expect(purchases).not.toContain("assignmentReadSql('native','commerce.sales')");
    expect(purchases).toContain("'sales_rd_followup_filter_purchase_read_sales':'sales_rd_followup_filter_purchase_read_nosales'");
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
    expect(purchases).not.toContain('const followupExists=');
    expect(purchases.match(/LOCK TABLE/g) ?? []).toHaveLength(0);
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
  });

  // Lane 904: followupSourceReadScope composition moved to the Rust registry.
  // Expected clauses are the retired TS renders (followupExists generator)
  // with the FP projection spliced at the retired interpolation point.
  const sourceScopeFamilies = [
    ['RECORDS_READ', 'SQL_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ', 'sales_rd_followup_source_scope_records_read', 3229, '69f8ae1e5e82d87d54e085ab42c8259cdeb5c4007ab292395291cc7428919534'],
    ['RECORDS_DENY', 'SQL_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY', 'sales_rd_followup_source_scope_records_deny', 3230, 'bfacabd67f17af93cf93a2c838396fe32b5d7d99178ff33c7a0b015edddc8672'],
    ['STAFF_READ', 'SQL_FOLLOWUP_SOURCE_SCOPE_STAFF_READ', 'sales_rd_followup_source_scope_staff_read', 3306, '8cb5ea97a491ea6173a4a0e81ce6d8dfadbc4e8c6f30e83a458cffbbc9d06dd0'],
    ['STAFF_DENY', 'SQL_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY', 'sales_rd_followup_source_scope_staff_deny', 3307, 'de2c0adb0f80d6654ef0ebb4484d2bab41e88ce76a5ef0343176eb42abb3c2d1'],
    ['INBOX_READ', 'SQL_FOLLOWUP_SOURCE_SCOPE_INBOX_READ', 'sales_rd_followup_source_scope_inbox_read', 3234, '2cf25fe363b489bb5d37832e1dad03617ac3549b19bd5a4591d8d9710bc700c9'],
    ['INBOX_DENY', 'SQL_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY', 'sales_rd_followup_source_scope_inbox_deny', 3235, '4662a14ac8841c1b29edc4c4960ec509fd40d2ff3640a8f70e26a590545e8337'],
  ] as const;

  test.each(sourceScopeFamilies)('%s source-scope statement is byte-identical and allow-listed', (_name, constant, kind, length, hash) => {
    const sql = rustSql(constant);
    expect(sql).toHaveLength(length);
    expect(createHash('sha256').update(sql).digest('hex')).toBe(hash);
    expect((sql.match(/\?/g) ?? []).length).toBe(7);
    expect(sql).toContain('SELECT 1 FROM customer_followups followup_projection WHERE followup_projection.id=');
    expect(sql).toContain(rustSql(_name.endsWith('_READ') ? 'SQL_PURCHASE_PROJECTION_FP_READ' : 'SQL_PURCHASE_PROJECTION_FP_DENY'));
    expect(registry).toContain(`"${kind}"`);
    expect(registry).toContain('bind_count: 0,');
    for (const word of ['INSERT', 'UPDATE ', 'DELETE', 'LOCK TABLE']) expect(sql.toUpperCase()).not.toContain(word);
  });

  test('TS source scope selects the owner kind by surface and permission with unchanged binds', () => {
    expect(purchases).not.toContain('const followupExists=');
    expect(purchases).not.toContain('SELECT 1 FROM customer_followups');
    expect(purchases).not.toContain('workspace_records.id');
    for (const [, , kind] of sourceScopeFamilies) expect(purchases).toContain(`'${kind}'`);
    expect(purchases).toContain("const read=hasPermission(actor,'commerce.read'),kind=surface==='records'?(read?'sales_rd_followup_source_scope_records_read':'sales_rd_followup_source_scope_records_deny')");
    expect(purchases).toContain("projection=await followupProjectionScope(database,actor,'followup_projection')");
    expect(purchases).toContain('return {where,args:projection.args};');
  });
});
