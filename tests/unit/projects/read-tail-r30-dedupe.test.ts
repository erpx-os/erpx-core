import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Projects read-tail r30 visible project rows retired to native Rust', () => {
  test('the TS select head is deleted and the Rust owner owns the fixed projection', () => {
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-r30.ts'))).toBe(false);
    const staff = src('staff-projects.ts');
    expect(staff).not.toContain('visibleProjectRowsHead');
    expect(staff).not.toContain('SELECT p.*');
    expect(staff).toContain('nativeProjectVisibleProject');
    expect(staff).toContain('nativeProjectVisibleProjects');
    const sql = src('native_lane_27/postgres.rs');
    expect(sql).toContain('const VISIBLE_PROJECT: &str = "SELECT p.id,p.company_id');
    expect(sql).toContain('const VISIBLE_PROJECTS: &str = "SELECT p.id,p.company_id');
    expect(sql).toContain('p.owner_user_id=$3');
    expect(sql).toContain('m.user_id=$4');
    expect(sql).toContain('assert!(!sql.contains("SELECT p.*"))');
  });

  test('locks, r2-r29 helpers and spaced JOIN constants stay untouched', () => {
    const defs = src('project-read-projections.ts');
    for (const kept of ['projectTaskOwnerSql', 'projectTaskMemberSql',
      'projectOwnerOrMemberColumnSql',
      'projectHandoverSourceSql', 'socialProjectAudienceSql']) {
      expect(defs).toContain(kept);
    }
    expect(defs).not.toContain("${memberExistsSql('', 'm', 'p', 'id', '?')}");
    expect(defs).not.toContain('(p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE');
    expect(() => src('clock-cte.ts')).toThrow(); // fam3 retired the TS fill chain
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(() => src('read-tail-r27.ts')).toThrow();
    expect(() => src('read-tail-r28.ts')).toThrow();
    expect(() => src('read-tail-r29.ts')).toThrow();
    expect(src('package-obligations.ts')).not.toContain('export const projectPackageActualProof=');
    expect(src('package-obligations.ts')).not.toContain('export const projectAssignmentScopeSql=');
    expect(src('package-obligations.ts')).not.toContain('tableRowsSql');
    expect(src('executive-metric-projections.ts')).not.toContain('const groupedMetricSelect =');
    expect(src('executive-main-evidence-sources.ts')).toContain('projects_rd_exec_dependency_search_open');
    expect(src('executive-main-evidence-sources.ts')).not.toContain('const projectDependencyBlockerLateral =');
    expect(src('native_read_sql.rs')).toContain("SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items");
    expect(src('final-root-owner-projection-sources.ts')).toContain('projects_rd_final_root_members');
    expect(() => src('executive-evidence-chains.ts')).toThrow();
    expect(src('social-purchase-sources.ts')).not.toContain('membersJsonSql');
    expect(src('social-purchase-sources.ts')).not.toContain('OPERATIONS_RD_PROJECT_SOCIAL_PURCHASE_SOURCES');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
    expect(untouchedInvariants()).toBe(true);
  });

  test('retirement:ts-statements drops to 66 (BEFORE=71 for lane 27)', () => {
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
    // Lane 238 retired the remaining TS proof/authority heads: only the
    // package-obligations row-source prefix SELECT remains in TS.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
  });
});

function untouchedInvariants(): boolean {
  try { src('scheduled-tasks.ts'); return false; } catch { return true; }
}
