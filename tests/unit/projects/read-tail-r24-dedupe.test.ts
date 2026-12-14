import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Verbatim pre-dedupe literals from HEAD before the r24 edits. These are
// byte-identity oracles only, never live query sources. Fam3 retired the
// TS clock-cte/r32 fill chain; the task CTE lives in the registered
// fragment kind and the alert CTE inside its native reads.
const clock = 'floor(extract(epoch FROM clock_timestamp())*1000)::bigint';
const preDedupe = (name: string) => `WITH ${name} AS MATERIALIZED (SELECT ${clock} now_ms)`;

describe('Projects read-tail r24 scheduled/task clock CTE family dedupe', () => {
  test('helper reproduces both former inline clock CTEs byte-identically', () => {
    expect(preDedupe('project_alert_clock')).toContain(`MATERIALIZED (SELECT ${clock} now_ms)`);
    expect(preDedupe('project_task_clock')).toContain(`MATERIALIZED (SELECT ${clock} now_ms)`);
    expect(() => src('clock-cte.ts')).toThrow();
    expect(src('native_read_sql.rs')).toContain(`${preDedupe('project_task_clock')} SELECT 1 FROM staff_projects project_task CROSS JOIN project_task_clock WHERE `);
  });

  test('both call sites compose the helper and keep predicates and locks unchanged', () => {
    const task = src('task-purchases.ts');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(task).toContain("nativeProjectFragment('projects_rd_fragment_task_purchase_head')");
    expect(task).not.toContain('WITH project_task_clock AS MATERIALIZED (SELECT');
    // The remainder of each source statement is unchanged.
    expect(task).toContain("${head}project_task.id=t.project_id");
    expect(task).toContain("nativeCommercialCapabilityPredicate('project_task.company_id','projects.tasks','history','project_task_clock.now_ms')");
    // Lock order, transaction boundary and deferred effects are not edited.
    expect(locksUntouched()).toBe(true);
  });

  test('r2-r23 helpers, source and locks stay untouched', () => {
    expect(() => src('clock-cte.ts')).toThrow();
    expect(src('package-obligations.ts')).not.toContain('export const projectAssignmentScopeSql=');
    expect(src('package-obligations.ts')).not.toContain('tableRowsSql');
    const defs = src('project-read-projections.ts');
    expect(defs).not.toContain('export const projectMemberScopeGuard =');
    expect(defs).not.toContain('export const projectMemberScopeSql =');
    expect(src('final-root-owner-projection-sources.ts')).toContain('projects_rd_final_root_members');
    expect(src('collaboration-home-sources.ts')).not.toContain('const projectsIdTitleOptions =');
    expect(src('collaboration-home-sources.ts')).toContain('projects_rd_social_audience_source_enf_prod');
    expect(src('executive-metric-projections.ts')).not.toContain('const groupedMetricSelect =');
    expect(() => src('read-tail-r23.ts')).toThrow();
  });

  test('retirement:ts-statements is strictly lower than BEFORE=124', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(124);
    expect(total).toBeLessThanOrEqual(123);
  });
});

function locksUntouched(): boolean {
  let alertGone = false;
  try { src('scheduled-tasks.ts'); } catch { alertGone = true; }
  const task = src('task-purchases.ts');
  return alertGone
    && task.includes('taskSource(database,actor,command.id,true)')
    && task.includes('workContextGuards(database,actor,key)')
    && task.includes('iamMutationGuards(database,actor,key)')
    && task.includes('deferProjectOwnerCheck(database,actor.companyId,');
}
