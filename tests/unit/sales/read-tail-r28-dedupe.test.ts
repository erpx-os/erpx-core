import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const registry = read('native_sales_read_sql.rs');
const source = existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts')) ? read('followup-source-sql.ts') : ''; // lane400 retired
const pricing = read('pricing-purchases.ts');
const purchases = read('followup-purchases.ts');
const metric = read('metric-purchases.ts');

// The pre-r28 rendered statements are now owner SQL in the native registry.
const pre = {
  pricing: '172d6ec948d417cbe094a4f2680dff96c5807b1ae3749da9036868635e4da27d',
  followup: '27dd2ceb1b57757c4d4a227733a0442b27f86092e8c46cbd661da3bcea0a74ab',
  metric: '8fdc97d69ebb06f24bba2824dfdb3009c57ee9ec0fc03d16a9f3921d4501e87c',
} as const;

function rustSql(constant: string): string {
  const start = registry.indexOf(`const ${constant}: &str`);
  expect(start).toBeGreaterThanOrEqual(0);
  let index = registry.indexOf('"', start) + 1;
  let value = '';
  while (index < registry.length) {
    if (registry[index] === '\\') { value += registry[index + 1] === 'n' ? '\n' : registry[index + 1]; index += 2; continue; }
    if (registry[index] === '"') break;
    value += registry[index++];
  }
  return value;
}
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

describe('Sales read-tail r28 assignment-authority family retired', () => {
  test.each([
    ['pricing', 'SQL_PRICING_SCOPE_READ', pre.pricing],
    ['followup', 'SQL_FOLLOWUP_AUTHORITY', pre.followup],
    ['metric', 'SQL_METRIC_AUTHORITY', pre.metric],
  ] as const)('%s authority read stays byte-identical in the native registry', (_name, constant, expected) => {
    const sql = rustSql(constant);
    expect(sha(sql)).toBe(expected);
    expect(sql).toContain('FROM assignments');
    expect(sql).toContain('iam_role_allows');
    expect(sql).toContain(' allowed FROM ');
  });

  test('one native authority read per caller replaces the TS generator', () => {
    expect(source).not.toContain('authorityScopeRead');
    expect(source).not.toContain('actorScopeTuple');
    expect(pricing).toContain('sales_rd_pricing_scope_read');
    expect(pricing).toContain('sales_rd_pricing_scope_sales');
    expect(purchases).toContain("'sales_rd_followup_authority'");
    expect(metric).toContain("'sales_rd_metric_authority'");
    expect(purchases).not.toContain('assignmentReadSql('); // filter kinds inline it
  });

  test('binds stay in assignment, scope, then optional guard order', () => {
    expect(pricing).toContain('[actor.assignmentId,actor.userId,actor.role,actor.companyId]');
    expect(purchases).toContain('[actor.assignmentId,actor.userId,actor.role,actor.companyId,record?.branch_id??actor.branchId,record?.department_id??actor.departmentId]');
    expect(metric).toContain('[actor.assignmentId,actor.userId,actor.role,actor.assignmentId,actor.companyId,actor.branchId,actor.departmentId]');
  });

  test('retirement:ts-statements stays strictly below the r28 BEFORE=58 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // lane400: tableRead composer retired with sales commercial projection (-1).
    expect(total).toBe(0);
    expect(total).toBeLessThan(58);
  });
});
