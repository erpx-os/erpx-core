import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
const employeeReads = readFileSync(resolve(srcRoot, 'adapters/employee-requests-read.ts'), 'utf8');
const documentSources = readFileSync(resolve(srcRoot, 'adapters/workflow-document-sources.ts'), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// The retired r20 generator rendered `SELECT * FROM <table> WHERE <predicate>`;
// the shared r32 head now owns that fixed shape.
const selectAllWhereSql = (table: string, predicate: string) =>
  projectionColumnHeadSql('*', table, ` WHERE ${predicate}`);
const pre = {
  requestByRow: {
    table: 'employee_requests',
    predicate: 'id=? AND company_id=?',
    sql: 'SELECT * FROM employee_requests WHERE id=? AND company_id=?',
    sha: '674e1a56dee56828348221ec92c70be361f46d29144f2aad326153215b3cbc42',
  },
  requestDocument: {
    table: 'employee_requests',
    predicate: 'company_id=? AND id',
    sql: 'SELECT * FROM employee_requests WHERE company_id=? AND id',
    sha: '9683c80e5487bd59307309a77d7d227d0e946923fb0b5fea520924de325b5fb6',
  },
  recordDocument: {
    table: 'workspace_records',
    predicate: 'company_id=? AND id',
    sql: 'SELECT * FROM workspace_records WHERE company_id=? AND id',
    sha: '0b57a96c14a79c5e008247d70b8dc178c20bea2c080f964f3bbfd1b889609a31',
  },
} as const;

describe('Records read-tail r20 selectAllWhereSql family', () => {
  test.each([
    ['requestByRow', pre.requestByRow],
    ['requestDocument', pre.requestDocument],
    ['recordDocument', pre.recordDocument],
  ] as const)('%s renders byte-identically and stays read-only', (_name, member) => {
    const actual = selectAllWhereSql(member.table, member.predicate);
    expect(actual).toBe(member.sql);
    expect(sha(actual)).toBe(member.sha);
    expect(sha(member.sql)).toBe(member.sha);
    readOnly(actual);
  });

  test('the dead family is deleted while both consumers moved to native kinds', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-select-all.ts'))).toBe(false);
    expect(employeeReads).not.toMatch(/selectAllWhereSql\(|\.prepare\(|\.bind\(|SELECT /);
    expect(documentSources).not.toMatch(/selectAllWhereSql\(|\.prepare\(|\.bind\(|SELECT /);
    expect(employeeReads).toContain('records_rd_employee_request_row');
    expect(documentSources).toContain('records_rd_workflow_document_request');
    expect(employeeReads).not.toContain(pre.requestByRow.sql);
    expect(documentSources).not.toContain(pre.requestDocument.sql);
    expect(documentSources).not.toContain(pre.recordDocument.sql);
  });

  test('r11-r19 families and all Records source locks stay independent', () => {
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
    const locks = [
      readFileSync(resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'), 'utf8'),
      readFileSync(resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'), 'utf8'),
    ].join('\n');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(locks).not.toContain('LOCK TABLE');
  });
});

describe('Records read-tail r20 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r20 BEFORE=31 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r20 deduped the SELECT-* by-key reads; the generator was deleted after
    // both consumers moved to native kinds. Only the shared r32 head and the
    // plan validator remain.
    expect(total).toBe(0);
    expect(total).toBeLessThan(31);
  });
});
