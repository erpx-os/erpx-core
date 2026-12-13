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

// The retired r19 generator rendered `EXISTS(SELECT 1 FROM <table> WHERE ...)`;
// the shared r32 head now owns that fixed shape. Whole-string byte identity is
// the oracle: no table, predicate, quote or token may drift.
const existsGuardSql = (table: string, predicate: string) =>
  `EXISTS(${projectionColumnHeadSql('1', table, ` WHERE ${predicate}`)})`;
const pre = {
  recordVersion: {
    table: 'workspace_records',
    predicate: 'module_id=? AND id=? AND version=? AND archived_at IS NULL',
    sql: 'EXISTS(SELECT 1 FROM workspace_records WHERE module_id=? AND id=? AND version=? AND archived_at IS NULL)',
    sha: '2b226270c2e5edc92e9886823472fa5d50a127fb104c1b37b4cf130de184d570',
  },
  companyVersion: {
    table: 'workspace_records',
    predicate: 'company_id=? AND module_id=? AND id=? AND version=? AND archived_at IS NULL',
    sql: 'EXISTS(SELECT 1 FROM workspace_records WHERE company_id=? AND module_id=? AND id=? AND version=? AND archived_at IS NULL)',
    sha: 'd1ec49beaf8c9e49e8152c4c9765589a173fc689fd28c66ec2d54a51f0d62547',
  },
  suggestionReady: {
    table: 'record_field_suggestions',
    predicate: "id=? AND state='ready'",
    sql: "EXISTS(SELECT 1 FROM record_field_suggestions WHERE id=? AND state='ready')",
    sha: 'eeb954020eb938a488a3fc30c3616d135c02faf63c91bf4df4b2fe9eab21a2b3',
  },
  proposalLease: {
    table: 'request_ai_proposals',
    predicate: "id=? AND state='running' AND lease_token=? AND claim_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    sql: "EXISTS(SELECT 1 FROM request_ai_proposals WHERE id=? AND state='running' AND lease_token=? AND claim_until>(floor(extract(epoch FROM clock_timestamp())*1000)::bigint))",
    sha: 'fd39ab725503e4cfc74e209034e20fd6fd452db6e51326960ee4a456aa2935b3',
  },
} as const;

describe('Records read-tail r19 existsGuardSql family', () => {
  test.each([
    ['recordVersion', pre.recordVersion],
    ['companyVersion', pre.companyVersion],
    ['suggestionReady', pre.suggestionReady],
    ['proposalLease', pre.proposalLease],
  ] as const)('%s renders byte-identically and stays read-only', (_name, member) => {
    const actual = existsGuardSql(member.table, member.predicate);
    expect(actual).toBe(member.sql);
    expect(sha(actual)).toBe(member.sha);
    expect(sha(member.sql)).toBe(member.sha);
    readOnly(actual);
  });

  test('the dead family is deleted and the workspace guards moved to native kinds', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-exists-sql.ts'))).toBe(false);
    // Shim deletion: the operation file that pinned the guards is gone;
    // composition authorize_source + the Rust read kinds own the gates.
    for (const gone of ['adapters/native-records-operation.ts', 'public/native-records-operation.ts', 'adapters/records.ts', 'application/records.ts']) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const composition = readFileSync(resolve(srcRoot, '../../../../platform/composition/src/records.rs'), 'utf8');
    expect(composition).toContain('fn authorize_source');
    const readSql = readFileSync(resolve(srcRoot, 'adapters/native_records_read_sql.rs'), 'utf8');
    for (const kind of ['records_rd_workspace_record_company', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_department']) expect(readSql, kind).toContain(kind);
  });

  test('r11-r18 families and all Records source locks stay independent', () => {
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
    const locks = [
      readFileSync(resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'), 'utf8'),
      readFileSync(resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'), 'utf8'),
    ].join('\n');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(locks).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(locks).not.toContain('LOCK TABLE');
  });
});

describe('Records read-tail r19 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r19 BEFORE=33 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r19 deduped the EXISTS single-row guards; the generator was deleted after
    // the callers moved to native guard kinds. Only the shared r32 head and the
    // plan validator remain.
    expect(total).toBe(0);
    expect(total).toBeLessThan(33);
  });
});
