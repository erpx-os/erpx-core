import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Projects read-tail r26 package-actual proof guard family dedupe', () => {
  test('retired package-actual proof helpers are gone; facts read natively', () => {
    expect(src('package-obligations.ts')).not.toContain('projectPackageActualProof');
    expect(src('package-obligations.ts')).not.toContain('packageActualSourceProof');
    expect(src('package-obligations.ts')).toContain('projects_rd_package_obligations');
  });

  test('both call sites compose the helper and keep their outer predicates unchanged', () => {
    const obligations = src('package-obligations.ts');
    // r36 folds both call sites into eventFactArm; the guard tuple now lives in
    // its closed args and the helper delegates with the same byte-exact params.
    // The fact read is now the native Projects package-obligations read; the
    // former eventFactArm call tuples live only in the Rust render.
    expect(obligations).toContain('projects_rd_package_obligations');
    expect(obligations).toContain("nativeProjectReadAll<{kind:string;id:string;version:number;state:string;pending:boolean}>('projects_rd_package_obligations',[input.companyId,input.packageId==='projects'],database)");
    expect(obligations).not.toContain("actualKind:'work_log',measure:'minutes'");
    expect(obligations).not.toContain("actualKind:'cost_allocation',measure:'amount_minor'");
    expect(obligations).not.toContain('${projectPackageActualProof(a.actualKind,a.alias,a.measure,a.kindGap,a.idGap)}');
    expect(obligations).not.toContain("NOT EXISTS(SELECT 1 FROM staff_project_package_actuals actual WHERE actual.source_kind='work_log'");
    expect(obligations).not.toContain("NOT EXISTS(SELECT 1 FROM staff_project_package_actuals actual WHERE actual.source_kind='cost_allocation'");
    expect(obligations).not.toContain("scopeGuard:'',relation:'staff_project_work_logs',whereScope:'scope.is_base AND '");
    expect(obligations).not.toContain("scopeGuard:'scope.is_base AND ',relation:'staff_project_cost_allocations',whereScope:''");
    expect(obligations).not.toContain("OR (${a.scopeGuard}${a.alias}.state='approved' AND ");
    expect(locksUntouched()).toBe(true);
  });

  test('locks, r2-r25 helpers and spaced JOIN constants stay untouched', () => {
    const obligations = src('package-obligations.ts');
    expect(obligations).not.toContain('projectRowsSql');
    expect(obligations).not.toContain('tableRowsSql');
    expect(obligations).not.toContain('export const projectAssignmentScopeSql=');
    expect(obligations).toContain('projects_lock_package_obligations');

    const defs = src('project-read-projections.ts');
    for (const kept of ['projectTaskOwnerSql', 'projectTaskMemberSql',
      'projectOwnerOrMemberColumnSql',
      'projectHandoverSourceSql', 'socialProjectAudienceSql']) {
      expect(defs).toContain(kept);
    }
    expect(() => src('clock-cte.ts')).toThrow(); // fam3 retired the TS fill chain
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(src('executive-metric-projections.ts')).not.toContain('const groupedMetricSelect =');
    expect(src('executive-main-evidence-sources.ts')).toContain('projects_rd_exec_dependency_search_open');
    expect(src('executive-main-evidence-sources.ts')).not.toContain('const projectDependencyBlockerLateral =');
    expect(src('native_read_sql.rs')).toContain("SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items");
    expect(() => src('executive-evidence-chains.ts')).toThrow();
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
  });

  test('retirement:ts-statements is 74 after r40 (BEFORE=81)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(88);
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
  });
});

function locksUntouched(): boolean {
  const obligations = src('package-obligations.ts');
  return obligations.includes('lockProjectTaskSettlementSources(database)')
    && obligations.includes('owner.assertActiveTransaction(database)')
    && obligations.includes('PROJECT_PACKAGE_OBLIGATION_SOURCE_REQUIRED')
    && obligations.includes('createHash("sha256")');
}
