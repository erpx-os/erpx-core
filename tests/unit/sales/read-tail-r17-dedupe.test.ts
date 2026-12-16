import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

// Lane 904 retired the TS `followupExists` generator: the three EXISTS guards
// it rendered are now owned by the Rust `command-plan` registry kinds
// (`sales_rd_followup_source_scope_*`), with the followup_projection EXISTS
// (FP_READ/FP_DENY) spliced at the retired interpolation point. The expected
// clauses below are the pre-dedupe renders, byte-for-byte.
const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const src = readFileSync(resolve(srcRoot, 'adapters/followup-purchases.ts'), 'utf8');
const registry = readFileSync(resolve(srcRoot, 'adapters/native_sales_read_sql.rs'), 'utf8');

function rustSql(constant: string): string {
  const marker = `const ${constant}: &str = "`;
  const at = registry.indexOf(marker);
  expect(at).toBeGreaterThanOrEqual(0);
  const end = registry.indexOf('";', at + marker.length);
  expect(end).toBeGreaterThan(at);
  return registry.slice(at + marker.length, end).replace(/\\n/g, '\n').replace(/\\"/g, '"');
}

// Retired generator, kept here as the byte oracle only.
const followupExists = (predicate: string, alias = '') =>
  `SELECT 1 FROM customer_followups${alias ? ` ${alias}` : ''} WHERE ${predicate}`;

function expectedScopeWhere(surface: 'records' | 'staff' | 'inbox', projectionWhere: string): string {
  const id = surface === 'records' ? 'workspace_records.id' : surface === 'staff' ? 'staff_notifications.record_id' : 'e.source_id';
  const company = surface === 'records' ? 'workspace_records.company_id' : surface === 'staff' ? 'staff_notifications.company_id' : 'e.company_id';
  const type = surface === 'staff' ? 'staff_notifications.record_type' : 'e.source_type';
  const actual = `EXISTS(${followupExists(`native.id=${id}`, 'native')})`;
  const relevant = surface === 'records' ? actual : `(${type}='customer_followup' OR ${actual})`;
  return `(NOT ${relevant} OR EXISTS(${followupExists(`followup_projection.id=${id} AND followup_projection.company_id=${company} AND ${projectionWhere}`, 'followup_projection')}))`;
}

const fpRead = rustSql('SQL_PURCHASE_PROJECTION_FP_READ');
const fpDeny = rustSql('SQL_PURCHASE_PROJECTION_FP_DENY');

const families = [
  ['records_read', 'SQL_FOLLOWUP_SOURCE_SCOPE_RECORDS_READ', expectedScopeWhere('records', fpRead)],
  ['records_deny', 'SQL_FOLLOWUP_SOURCE_SCOPE_RECORDS_DENY', expectedScopeWhere('records', fpDeny)],
  ['staff_read', 'SQL_FOLLOWUP_SOURCE_SCOPE_STAFF_READ', expectedScopeWhere('staff', fpRead)],
  ['staff_deny', 'SQL_FOLLOWUP_SOURCE_SCOPE_STAFF_DENY', expectedScopeWhere('staff', fpDeny)],
  ['inbox_read', 'SQL_FOLLOWUP_SOURCE_SCOPE_INBOX_READ', expectedScopeWhere('inbox', fpRead)],
  ['inbox_deny', 'SQL_FOLLOWUP_SOURCE_SCOPE_INBOX_DENY', expectedScopeWhere('inbox', fpDeny)],
] as const;

describe('Sales read-tail r17 followupExists generator family (lane 904: Rust-owned)', () => {
  test.each(families)('%s rendered clause stays byte-identical in the Rust registry', (_name, constant, expected) => {
    const actual = rustSql(constant);
    expect(actual).toBe(expected);
    expect(createHash('sha256').update(actual).digest('hex')).toBe(
      createHash('sha256').update(expected).digest('hex'),
    );
    expect((actual.match(/\?/g) ?? []).length).toBe(7);
  });

  test('the TS generator is retired and the owner kinds cross the wire instead', () => {
    expect(src).not.toContain('const followupExists=');
    expect(src).not.toContain('SELECT 1 FROM customer_followups');
    expect(src.match(/nativeSalesPlan\(/g) ?? []).toHaveLength(1);
    for (const surface of ['records', 'staff', 'inbox']) {
      for (const perm of ['read', 'deny']) {
        expect(src).toContain(`'sales_rd_followup_source_scope_${surface}_${perm}'`);
        expect(registry).toContain(`"sales_rd_followup_source_scope_${surface}_${perm}"`);
      }
    }
  });

  test('r7-r16 generators and source locks stay independent and untouched', () => {
    const obligations = readFileSync(resolve(srcRoot, 'adapters/package-obligations.ts'), 'utf8');
    for (const literal of [
      'const orderDeliveryExistsSql=', // r7, retired lane264
      'const commandAuditPrefixSql=', // r9, retired lane264
      'const factKind=', // r14, retired lane264
      'const scopedSource=', // r16, retired lane264
      'const ecommerceOrderScope=', // r7, collapsed in r27, retired lane264
    ]) expect(obligations).not.toContain(literal);
    expect(obligations).not.toContain('const allRows='); // r13 retired lane206
    expect(src.match(/LOCK TABLE/g) ?? []).toHaveLength(0);
    expect(src).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
  });
});

describe('Sales read-tail r17 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r17 BEFORE=70 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(70);
  });
});
