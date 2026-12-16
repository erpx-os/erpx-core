import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// The r23 authority-read helper and its package-obligations scope delegate
// retired with the native authority kinds; neither export remains.
describe('Projects read-tail r23 assignment-authority read pair dedupe', () => {
  test('retired helper modules are gone; guards delegate to native kinds', () => {
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(src('package-obligations.ts')).not.toContain('projectAssignmentScopeSql');
  });

  test('both call sites now run the byte-identical native authority kinds', () => {
    const purchases = src('purchases.ts');
    const metric = src('metric-purchases.ts');
    expect(purchases).toContain('projects_rd_purchase_assignment_authority');
    expect(purchases).toContain('[actor.assignmentId,actor.userId,actor.role,permission,scope.company_id,scope.branch_id,scope.department_id]');
    expect(metric).toContain('projects_rd_metric_assignment_authority');
    expect(metric).toContain('[actor.assignmentId,actor.userId,actor.role,permission,actor.companyId,actor.branchId,actor.departmentId]');
    expect(purchases).not.toContain('projectAssignmentAuthorityReadSql(');
    expect(metric).not.toContain('projectAssignmentAuthorityReadSql(');
    expect(purchases).not.toContain('SELECT ${assignmentReadSql(');
    expect(metric).not.toContain('SELECT ${assignmentReadSql(');
    expect(purchases).not.toContain('projectAssignmentScopeSql("project_scope")');
  });

  test('r2-r22 helpers, source and locks stay untouched', () => {
    expect(src('package-obligations.ts')).not.toContain('export const projectAssignmentScopeSql=');
    expect(src('package-obligations.ts')).not.toContain('tableRowsSql');
    const defs = src('project-read-projections.ts');
    expect(defs).not.toContain('export const projectMemberScopeGuard =');
    expect(defs).not.toContain('export const projectMemberScopeSql =');
    expect(src('final-root-owner-projection-sources.ts')).toContain('projects_rd_final_root_members');
    expect(src('collaboration-home-sources.ts')).not.toContain('const projectsIdTitleOptions =');
    expect(src('collaboration-home-sources.ts')).toContain('projects_rd_social_audience_options_enf_prod');
    expect(src('executive-metric-projections.ts')).not.toContain('const groupedMetricSelect =');
    // Lock guards and purchase boundaries are not edited by this read-only dedupe.
    expect(purchasesLocks()).toBe(true);
  });

  test('retirement:ts-statements is strictly lower than BEFORE=125', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(125);
    expect(total).toBeLessThanOrEqual(124);
  });
});

function purchasesLocks(): boolean {
  const text = src('purchases.ts');
  return text.includes('projects_lock_project_members_share_exclusive')
    && text.includes('companyPurchaseReadLocks(database,companyId)')
    && text.includes('lockQueuedCommandAuthority(database)');
}
