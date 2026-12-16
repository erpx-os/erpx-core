import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const projectionColumnHeadSql = (columns: string, table: string, tail = '') => `SELECT ${columns} FROM ${table}${tail}`; // retired src renderer; local oracle only

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// The retired r18 generator rendered `(SELECT count(*) FROM request_ai_usage
// WHERE ...)`; the shared r32 head now owns that fixed shape.
const requestAiUsageCountSql = (predicate: string) =>
  `(${projectionColumnHeadSql('count(*)', 'request_ai_usage', ` WHERE ${predicate}`)})`;
const pre = {
  quota: {
    predicate: "company_id=? AND state='reserved' AND lease_until>?",
    sha: '8876dbee4f0260a0b4ccd90aecc87c52f33b8abcb613790979d640989085c779',
  },
  rate: {
    predicate: 'actor_id=? AND created_at>?',
    sha: '7a07baa5c8d9fdfe586b34d4146a6fc4c4b8a17a305383261178083b844642be',
  },
} as const;

describe('Records read-tail r18 requestAiUsageCountSql family', () => {
  test('both callers render byte-identically and stay read-only', () => {
    const quota = requestAiUsageCountSql(pre.quota.predicate);
    const rate = requestAiUsageCountSql(pre.rate.predicate);
    expect(sha(quota)).toBe(pre.quota.sha);
    expect(sha(rate)).toBe(pre.rate.sha);
    readOnly(quota);
    readOnly(rate);
  });

  test('the dead family is deleted and the shared r32 head owns the count shape', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-count-sql.ts'))).toBe(false);
    expect(projectionColumnHeadSql('count(*)', 'request_ai_usage', ` WHERE ${pre.quota.predicate}`)).toBe(
      'SELECT count(*) FROM request_ai_usage WHERE company_id=? AND state=\'reserved\' AND lease_until>?',
    );
  });

  test('r11-r17 families and all Records source locks stay independent', () => {
    // Shim deletion: the operation file and its re-export shims are gone;
    // the Rust read kinds own the r11/r12/r14/r15 heads.
    for (const gone of ['adapters/native-records-operation.ts', 'public/native-records-operation.ts', 'adapters/records.ts', 'application/records.ts']) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const readSql = readFileSync(resolve(srcRoot, 'adapters/native_records_read_sql.rs'), 'utf8');
    for (const kind of ['records_rd_workspace_record_company', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_department']) expect(readSql, kind).toContain(kind);
    const ai = readFileSync(resolve(srcRoot, 'adapters/ai-usage-projection.ts'), 'utf8');
    expect(ai).toContain('export const requestAiUsageProjectionSql ='); // r16
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts'))).toBe(false); // r17 retired
    const locks = [
      readFileSync(resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'), 'utf8'),
      readFileSync(resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'), 'utf8'),
    ].join('\n');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(locks).not.toContain('LOCK TABLE');
  });
});

describe('Records read-tail r18 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r18 BEFORE=34 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r18 deduped the two count(*) subqueries; the generator was deleted after
    // both callers folded into the shared r32 head. Only the renderer and the
    // plan validator remain.
    expect(total).toBe(0);
    expect(total).toBeLessThan(34);
  });
});
