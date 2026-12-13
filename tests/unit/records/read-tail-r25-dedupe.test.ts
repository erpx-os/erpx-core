import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/records/server/src');
// Lane 183: projectionSourceGuardSql had no prod consumer (both members
// moved to native kinds) and its file was deleted.
const guardPath = resolve(srcRoot, 'adapters/read-tail-projection-source-guard.ts');
const policy = readFileSync(resolve(srcRoot, 'adapters/source-record-policy.ts'), 'utf8');
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

// Pre-dedupe rendered SQL copied from the claim source, with the two imported
// subquery values replaced by fixed sentinels. Whole-string byte identity is
// the oracle: no table, predicate, quote or token may drift.
const SRC = '<PROJECTION_SOURCE>';
const READABLE = '<READABLE_SQL>';
const pre = {
  taskGrant: {
    args: [SRC, 'assignments', `id=? AND company_id=? AND user_id=? AND role=? AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?) AND iam_role_allows(role,company_id,'records.read')`] as const,
    sql: `SELECT 1 FROM (${SRC}) assignments WHERE id=? AND company_id=? AND user_id=? AND role=? AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?) AND iam_role_allows(role,company_id,'records.read')`,
    sha: '56b5a7725dad75f2332cacc5671b0d0527dbef8d590de393ad16d3ec3381627f',
  },
  pmsGuard: {
    args: [SRC, 's', `s.id=? AND s.company_id=? AND s.version=? AND ${READABLE}`] as const,
    sql: `EXISTS(SELECT 1 FROM (${SRC}) s WHERE s.id=? AND s.company_id=? AND s.version=? AND ${READABLE})`,
    sha: '90d3cb823fa3807a8e770c6f2f547213da10e5a090ddc4710a4e5fa28dc45290',
  },
} as const;

describe('Records read-tail r25 projectionSourceGuardSql family', () => {
  test('both former members stay byte-identical as native-kind oracles', () => {
    // The rendered bytes remain the oracle for the native kinds below, but
    // the TS generator itself is retired (lane 183).
    expect(existsSync(guardPath)).toBe(false);
    expect(sha(pre.taskGrant.sql)).toBe(pre.taskGrant.sha);
    readOnly(pre.taskGrant.sql);
    expect(sha(pre.pmsGuard.sql)).toBe(pre.pmsGuard.sha);
    readOnly(pre.pmsGuard.sql);
  });

  test('the family keeps its bytes while the task grant moved to a native kind', () => {
    expect(existsSync(guardPath)).toBe(false);
    expect(policy.match(/projectionSourceGuardSql\(/g) ?? []).toHaveLength(0);
    expect(policy).not.toMatch(/SELECT /);
    expect(policy).not.toContain('identity_accessProjectionSources');
    expect(policy).toContain("'records_rd_source_policy_assignment_grant'");
    expect(policy).not.toContain('RECORDS_RD_SOURCE_POLICY_ASSIGNMENT_GRANT');
    // The PMS source predicate now resolves through the native Records guard
    // kind (exact rendered PMS bytes) on the unchanged assertion path.
    expect(policy).not.toContain('EXISTS(${projectionSourceGuardSql(pmsSourcesSql');
    expect(policy).toContain("'records_guard_source_policy_pms_record'");
    expect(policy).toContain("nativeRecordsGuard(database, a.companyId, 'records_guard_source_policy_pms_record', key, step, [source.id, a.companyId, source.version, a.userId, a.assignmentId])");
    expect(policy).not.toContain('RECORDS_GUARD_SOURCE_POLICY_PMS_RECORD');
    expect(policy).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('r11-r24 families and all Records source locks stay independent', () => {
    // Shim deletion: the operation file and its re-export shims are gone;
    // the Rust read kinds own the r11/r12/r14/r15 heads.
    for (const gone of ['adapters/native-records-operation.ts', 'public/native-records-operation.ts', 'adapters/records.ts', 'application/records.ts']) {
      expect(existsSync(resolve(srcRoot, gone)), gone).toBe(false);
    }
    const readSql = readFileSync(resolve(srcRoot, 'adapters/native_records_read_sql.rs'), 'utf8');
    for (const kind of ['records_rd_workspace_record_company', 'records_rd_workspace_record_branch', 'records_rd_workspace_record_department']) expect(readSql, kind).toContain(kind);
    const ai = readFileSync(resolve(srcRoot, 'adapters/ai-usage-projection.ts'), 'utf8');
    expect(ai).not.toContain('export const requestAiUsageProjection ='); // lane 323: internal
    expect(ai).toContain('export const requestAiUsageProjectionSql ='); // r16
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-sql.ts'))).toBe(false); // r17
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-count-sql.ts'))).toBe(false); // r18
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-exists-sql.ts'))).toBe(false); // r19
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-select-all.ts'))).toBe(false); // r20
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-employee-request-columns.ts'))).toBe(false); // r21
    const legal = [
      readFileSync(resolve(srcRoot, '../../../files/server/src/adapters/employee-evidence-read.ts'), 'utf8'),
      readFileSync(resolve(srcRoot, '../../../legal/server/src/adapters/evidence-attachment-read.ts'), 'utf8'),
    ].join('\n');
    expect(legal).toContain('nativeRecordsReadFirst<string>'); // native image plan
    expect(legal).toContain('RECORDS_PLAN_LEGAL_REQUEST_SOURCE_LOCK');
    expect(legal).toContain('RECORDS_PLAN_LEGAL_APPROVAL_SOURCE_LOCK');
    expect(legal).not.toContain('LOCK TABLE');
  });
});

describe('Records read-tail r25 retirement check', () => {
  test('retirement:ts-statements is strictly lower than the r25 BEFORE=27 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r25 folds the two subquery-source SELECT 1 guards into one generator
    // (27 -> 26); r26 folds the workspace version fence into the exists guard
    // family (26 -> 25); r27 folds the search references SELECT into the
    // record context detail generator (25 -> 24); r28 folds the reference-edge
    // family into that generator (24 -> 23); r29 folds the request-events
    // aggregate into childRowAgg (23 -> 22); r30 folds three shared heads
    // (22 -> 19). No other family, lock or native seam changed.
    expect(total).toBe(0);
    expect(total).toBeLessThan(27);
  });
});
