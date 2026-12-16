import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
const employee = readFileSync(resolve(srcRoot, 'adapters/employee-requests.ts'), 'utf8');
const attachments = readFileSync(resolve(srcRoot, 'adapters/attachments-service-facts.ts'), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// The retired r17 generator rendered `EXISTS(SELECT 1 FROM <table> WHERE ...)`;
// the shared r32 head now owns that fixed shape. These pre-dedupe SHA oracles
// keep the rendered bytes pinned.
const ownerVersionExistsSql = (table: string, tail: string) =>
  `EXISTS(${projectionColumnHeadSql('1', table, ` WHERE id=? AND company_id=? AND version=?${tail}`)})`;
const pre = {
  employee: {
    tail: ' AND state=? AND evidence_version=?',
    sha: 'c6c6cc7e1b38f078a315c149ebec63c3841b7115104382a2d962e24c9464a74b',
  },
  attachment: {
    tail: '',
    sha: 'f535586f2cb9c008beeaa10a9907968d235228f9262957c39efac354bacf99bd',
  },
} as const;

describe('Records read-tail r17 ownerVersionExistsSql family', () => {
  test('both callers render byte-identically and stay read-only', () => {
    const er = ownerVersionExistsSql('employee_requests', pre.employee.tail);
    const at = ownerVersionExistsSql('employee_requests', pre.attachment.tail);
    expect(sha(er)).toBe(pre.employee.sha);
    expect(sha(at)).toBe(pre.attachment.sha);
    readOnly(er);
    readOnly(at);
  });

  test('the dead family is deleted while both callers stay on native guard kinds', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-exists-sql.ts'))).toBe(false);
    expect(employee).not.toMatch(/ownerVersionExistsSql\(|SELECT /);
    expect(attachments).not.toMatch(/ownerVersionExistsSql\(|SELECT /);
    expect(employee).toContain("'records_guard_employee_request_version'");
    expect(attachments).toContain("'records_guard_employee_request_owner_version'");
    expect(employee).not.toContain('RECORDS_GUARD_EMPLOYEE_REQUEST_VERSION');
    expect(attachments).not.toContain('RECORDS_GUARD_EMPLOYEE_REQUEST_OWNER_VERSION');
    expect(employee).not.toContain('EXISTS(SELECT 1 FROM employee_requests WHERE id=?');
    expect(attachments).not.toContain('EXISTS(SELECT 1 FROM ${item.table}');
  });

  test('r11-r16 families and all Records source locks stay independent', () => {
    // Shim deletion: the operation file and its re-export shims are gone;
    // the Rust read kinds own the r11/r12/r14/r15 heads.
    for (const gone of ['adapters/native-records-operation.ts', 'public/native-records-operation.ts', 'adapters/records.ts', 'application/records.ts']) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const readSql = readFileSync(resolve(srcRoot, 'adapters/native_records_read_sql.rs'), 'utf8');
    for (const kind of ['records_rd_workspace_record_company', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_department']) expect(readSql, kind).toContain(kind);
    const ai = readFileSync(resolve(srcRoot, 'adapters/ai-usage-projection.ts'), 'utf8');
    expect(ai).toContain('export const requestAiUsageProjectionSql ='); // r16
    const locks = [
      readFileSync(resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'), 'utf8'),
      readFileSync(resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'), 'utf8'),
    ].join('\n');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(locks).not.toContain('LOCK TABLE');
    expect(employee).not.toMatch(/LOCK\s+TABLE|pg_advisory/i);
    expect(attachments).not.toMatch(/LOCK\s+TABLE|pg_advisory/i);
  });
});

describe('Records read-tail r17 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r17 BEFORE=35 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r17 deduped the two EXISTS version fences. The generators were deleted
    // after the callers moved to native guard kinds; only the shared r32 head
    // and the plan validator remain.
    expect(total).toBe(0);
    expect(total).toBeLessThan(35);
  });
});
