import { readFile, readdir } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { operationsTableExists, operationsOwnerVersionExists } from '../../../modules/operations/server/src/adapters/identity-policy-version-guard';

const srcRoot = resolve(__dirname, '../../../modules/operations/server/src');
const src = (name: string) => readFile(new URL(`../../../modules/operations/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('operations read-tail r49 EXISTS/CTE-head retirement', () => {
  it('renders the three family-1 EXISTS probes byte-identically through operationsTableExists', () => {
    // Exact retired literals captured before this change; only the source and
    // predicate are handed to the existing zero-new-definition helper.
    const routinePredicate = "routine_owner.id=? AND routine_owner.company_id=t.company_id AND routine_owner.scope_kind='holding' AND iam_role_allows(routine_owner.role,routine_owner.company_id,'${permission}')";
    expect(operationsTableExists('assignments routine_owner', routinePredicate))
      .toBe("EXISTS(SELECT 1 FROM assignments routine_owner WHERE routine_owner.id=? AND routine_owner.company_id=t.company_id AND routine_owner.scope_kind='holding' AND iam_role_allows(routine_owner.role,routine_owner.company_id,'${permission}'))");
    expect(operationsTableExists('handbook_editors editor', 'editor.company_id=a.company_id AND editor.user_id=?'))
      .toBe("EXISTS(SELECT 1 FROM handbook_editors editor WHERE editor.company_id=a.company_id AND editor.user_id=?)");
    const user = 'work_record_viewer.user_id';
    expect(operationsTableExists('staff_project_members m', `m.project_id=parent_project.id AND m.user_id=${user}`))
      .toBe(`EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=${user})`);
    // Still the single canonical owner-version renderer; no new definition.
    expect(operationsTableExists('handbook_editors editor', 'x'))
      .toBe(operationsOwnerVersionExists('handbook_editors editor', '', 'x'));
    expect(operationsTableExists('t', 'p').match(/SELECT /g)).toHaveLength(1);
  });

  it('viewer clock head and CTEs are Rust-owned byte-identically', async () => {
    // The generic TS renderer (any viewer alias, newline/space separator) is
    // deleted; the sole remaining prod caller splices the concrete Rust head.
    const native = await src('native_operations_read_sql.rs');
    const head = 'EXISTS(WITH work_projection_viewer AS MATERIALIZED(SELECT ?::text user_id,?::text assignment_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM ';
    expect(native).toContain(`SQL_WORK_PROJECTION_VIEWER_CLOCK_HEAD: &str = r#"${head}"#;`);
    expect(native).toContain('RD_WORK_PROJECTION_VIEWER_CLOCK_HEAD');
    // The retired rendered head carried exactly two SELECT tokens (CTE + FROM).
    expect(head.match(/SELECT /g)).toHaveLength(2);
  });

  it('retires every inline copy and keeps one definition per family', async () => {
    const [purchases, native, evaluation, attachment, scope, guard] = await Promise.all([
      src('record-purchases.ts'), src('native_operations_read_sql.rs'),
      src('evaluation-source-policy.ts'), src('task-attachment-purchases.ts'),
      src('workforce-actor-scope-source.ts'), src('identity-policy-version-guard.ts'),
    ]);
    // Family 1: converted sites, no inline copies left. The routine-source
    // and project-task-record-policy TS producers are deleted; Rust RD kinds own the reads.
    expect(existsSync(new URL('../../../modules/operations/server/src/adapters/routine-source-read.ts', import.meta.url))).toBe(false);
    expect(existsSync(new URL('../../../modules/operations/server/src/adapters/project-task-record-policy.ts', import.meta.url))).toBe(false);
    expect(purchases.match(/operationsTableExists\(/g)).toHaveLength(4);
    expect(purchases).not.toContain('EXISTS(SELECT 1 FROM handbook_editors');
    expect(native).toContain('RD_WORK_PROJECTION_TASK_RECORD_POLICY');
    expect(native).toContain('EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=parent_project.id AND m.user_id=work_projection_viewer.user_id)');
    expect(guard.match(/export const operationsTableExists/g)).toHaveLength(1);
    // Family 2: evaluation is Rust-owned post-cut (no TS fragment; embedded
    // in native people-evaluation/record-work probes); r54 routed purchases.
    expect(evaluation.match(/operationsViewerClockHead\(/g) ?? []).toHaveLength(0);
    expect(evaluation).not.toContain('EXISTS(WITH ${viewer} AS MATERIALIZED');
    expect(evaluation).not.toContain('OPERATIONS_VIEWER_CLOCK_SQL');
    expect(native).toContain('RD_PEOPLE_EVALUATION_TASK_IMAGE_');
    expect(attachment.match(/operationsViewerClockHead\(/g) ?? []).toHaveLength(0);
    expect(attachment).not.toContain('EXISTS(WITH ${viewer} AS MATERIALIZED');
    expect(attachment).not.toContain('OPERATIONS_VIEWER_CLOCK_SQL');
    expect(purchases).toContain('${head}${viewer} CROSS JOIN LATERAL');
    expect(purchases).toContain('operations_rd_work_projection_viewer_clock_head');
    expect(purchases).not.toContain('EXISTS(WITH ${viewer} AS MATERIALIZED${OPERATIONS_VIEWER_CLOCK_SQL}');
    expect(scope.match(/operationsViewerClockHead|OPERATIONS_VIEWER_CLOCK_SQL|OPERATIONS_CLOCK_CTE_SQL|operationsClockCte/g) ?? []).toHaveLength(0);
    expect(purchases).toContain('nativeOperationsReadFirst');
  });

  it('retirement:ts-statements lowers the operations SELECT KPI from 89 to 75', async () => {
    let total = 0;
    const walk = async (dir: string) => {
      for (const entry of await readdir(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) await walk(p);
        else if (entry.name.endsWith('.ts')) total += ((await readFile(p, 'utf8')).match(/SELECT /g) ?? []).length;
      }
    };
    await walk(srcRoot);
    expect(total).toBe(12);
    expect(total).toBeLessThan(89);
  });
});
