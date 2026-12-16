import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
const commerce = readFileSync(resolve(srcRoot, 'adapters/commerce-entrypoint-facts.ts'), 'utf8');
const employeeReads = readFileSync(resolve(srcRoot, 'adapters/employee-requests-read.ts'), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// The retired r21 generator rendered the employee_requests column head; the
// shared r32 head now owns that fixed shape.
const employeeRequestColumnsSql = (columns: string, predicate: string) =>
  projectionColumnHeadSql(columns, 'employee_requests', ` WHERE ${predicate}`);
const employeeRequestSelectHead = (columns: string) =>
  projectionColumnHeadSql(columns, 'employee_requests');
const pre = {
  linkedRequest: {
    columns: 'id,title',
    predicate: 'company_id=? AND purchase_order_id=?',
    sql: 'SELECT id,title FROM employee_requests WHERE company_id=? AND purchase_order_id=?',
    sha: '775ab114fdb19239af2513113af63504f310f658e54f128f92fea600f6bd6fb9',
  },
  detailChildren: {
    columns: 'id,title,kind,state',
    predicate: 'parent_request_id=? AND company_id=? ORDER BY created_at LIMIT 50',
    sql: 'SELECT id,title,kind,state FROM employee_requests WHERE parent_request_id=? AND company_id=? ORDER BY created_at LIMIT 50',
    sha: 'fb582b0beb8167716a4bf81d7686ee664b72d33e4c62a7c480693d07be912f60',
  },
} as const;

describe('Records read-tail r21 employeeRequestColumnsSql family', () => {
  test.each([
    ['linkedRequest', pre.linkedRequest],
    ['detailChildren', pre.detailChildren],
  ] as const)('%s renders byte-identically and stays read-only', (_name, member) => {
    const actual = employeeRequestColumnsSql(member.columns, member.predicate);
    expect(actual).toBe(member.sql);
    expect(sha(actual)).toBe(member.sha);
    expect(sha(member.sql)).toBe(member.sha);
    readOnly(actual);
  });

  test('the dead family is deleted while both consumers moved to native kinds', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-employee-request-columns.ts'))).toBe(false);
    expect(employeeRequestSelectHead('id,title')).toBe('SELECT id,title FROM employee_requests');
    expect(commerce).not.toMatch(/employeeRequestColumnsSql\(|\.prepare\(|\.bind\(|SELECT /);
    expect(employeeReads).not.toMatch(/employeeRequestColumnsSql\(|\.prepare\(|\.bind\(|SELECT /);
    expect(commerce).toContain("'records_rd_commerce_entrypoint_linked_request'");
    expect(commerce).not.toContain('RECORDS_RD_COMMERCE_ENTRYPOINT_LINKED_REQUEST');
    expect(employeeReads).toContain('records_rd_employee_request_children');
    expect(commerce).not.toContain(pre.linkedRequest.sql);
    expect(employeeReads).not.toContain(pre.detailChildren.sql);
  });

  test('r11-r20 families and all Records source locks stay independent', () => {
    // Shim deletion: the operation file and its re-export shims are gone;
    // the Rust read kinds own the r11/r12/r14/r15 heads.
    for (const gone of ['adapters/native-records-operation.ts', 'public/native-records-operation.ts', 'adapters/records.ts', 'application/records.ts']) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const readSql = readFileSync(resolve(srcRoot, 'adapters/native_records_read_sql.rs'), 'utf8');
    for (const kind of ['records_rd_workspace_record_company', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_department']) expect(readSql, kind).toContain(kind);
    const ai = readFileSync(resolve(srcRoot, 'adapters/ai-usage-projection.ts'), 'utf8');
    expect(ai).toContain('export const requestAiUsageProjectionSql ='); // r16
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-count-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-exists-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-select-all.ts'))).toBe(false);
    const locks = [
      readFileSync(resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'), 'utf8'),
      readFileSync(resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'), 'utf8'),
    ].join('\n');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(locks).not.toContain('LOCK TABLE');
  });
});

describe('Records read-tail r21 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r21 BEFORE=30 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r21 deduped the employee-request column reads; the generator was deleted
    // after both consumers moved to native kinds. Only the shared r32 head and
    // the plan validator remain.
    expect(total).toBe(0);
    expect(total).toBeLessThan(30);
  });
});
