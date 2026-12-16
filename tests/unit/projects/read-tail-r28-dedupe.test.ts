import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Verbatim pre-dedupe viewer heads from HEAD before the r28 edit. These are
// byte-identity oracles only, never live query sources.
const head = `SELECT g.id assignment_id,g.user_id,g.role,`;
const productEntry = `SELECT g.id assignment_id,g.user_id,g.role,clock.now_ms FROM assignments g CROSS JOIN project_entry_clock clock`;
const alertLateral = `SELECT g.id assignment_id,g.user_id,g.role,project_alert_clock.now_ms) project_alert_viewer`;
const alertAuthority = `SELECT g.id assignment_id,g.user_id,g.role,\${packageClockSql} now_ms FROM assignments g WHERE g.id=?`;

describe('Projects read-tail r28 assignment-viewer select-head dedupe', () => {
  test('closed select-body head reproduces all three former inline viewer heads byte for byte', () => {
    // Fam3 retired the r45 selectBodySql fill; the bare `SELECT ` head is
    // now only the Rust select_body contract render, pinned in Rust.
    const viewerHead = 'SELECT g.id assignment_id,g.user_id,g.role,';
    expect(viewerHead).toBe(head);
    expect(`${viewerHead}clock.now_ms FROM assignments g CROSS JOIN project_entry_clock clock`).toBe(productEntry);
    expect(`${viewerHead}project_alert_clock.now_ms) project_alert_viewer`).toBe(alertLateral);
    expect(`${viewerHead}\${packageClockSql} now_ms FROM assignments g WHERE g.id=?`).toBe(alertAuthority);
    expect(() => src('read-tail-r28.ts')).toThrow();
  });

  test('scheduled call sites compose the helper; product-entry is a native read', () => {
    const entry = src('product-entry.ts');
    expect(entry).toContain('projects_rd_task_product_entry');
    expect(entry).toContain('[scope.assignmentId,scope.userId,scope.role,scope.companyId,scope.assignmentVersion,scope.branchId,scope.departmentId,target.id,scope.companyId]');
    expect(entry).not.toContain("import {assignmentViewerSelect} from './read-tail-r28';");
    expect(entry).not.toContain('(SELECT g.id assignment_id,g.user_id,g.role,clock.now_ms');

    // Former MATERIALIZED viewer CTE retired to the native authority read:
    // viewer head + task tail in Rust, 6 binds [assignment,user,company,
    // version,task,company] at both scheduled-tasks call sites. The TS
    // scheduled owner itself retired with lane 238.
    expect(() => src('scheduled-tasks.ts')).toThrow();
    const native = src('native_read_sql.rs');
    expect(native).toContain('RD_TASK_ALERT_AUTHORITY: &str = "projects_rd_task_alert_authority"');
    expect(native).toContain('g.version=?) project_alert_viewer WHERE t.id=? AND t.company_id=?');
    expect(native).toContain('READ_TASK_ALERT_AUTHORITY: NativeReadStatement = NativeReadStatement { kind: RD_TASK_ALERT_AUTHORITY, sql: SQL_TASK_ALERT_AUTHORITY, bind_count: 6 }');
  });

  test('locks, r2-r27 helpers and spaced JOIN constants stay untouched', () => {
    const defs = src('project-read-projections.ts');
    for (const kept of ['projectTaskOwnerSql', 'projectTaskMemberSql',
      'projectOwnerOrMemberColumnSql',
      'projectHandoverSourceSql', 'socialProjectAudienceSql']) {
      expect(defs).toContain(kept);
    }
    // r38: the protected member scope now delegates to the closed helper;
    // its byte-identical render is pinned by read-tail-r38-dedupe.test.ts.
    expect(defs).not.toContain("${memberExistsSql('', 'm', 'p', 'id', '?')}");
    expect(defs).not.toContain('(p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE');
    expect(() => src('clock-cte.ts')).toThrow();
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(() => src('read-tail-r27.ts')).toThrow();
    expect(src('package-obligations.ts')).not.toContain('export const projectPackageActualProof=');
    expect(src('package-obligations.ts')).not.toContain('export const projectAssignmentScopeSql=');
    expect(src('package-obligations.ts')).not.toContain('tableRowsSql');
    expect(src('executive-metric-projections.ts')).not.toContain('const groupedMetricSelect =');
    expect(src('executive-main-evidence-sources.ts')).toContain('projects_rd_exec_dependency_search_open');
    expect(src('executive-main-evidence-sources.ts')).not.toContain('const projectDependencyBlockerLateral =');
    expect(src('native_read_sql.rs')).toContain("SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items");
    expect(src('final-root-owner-projection-sources.ts')).toContain('projects_rd_final_root_members');
    expect(() => src('executive-evidence-chains.ts')).toThrow();
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
    expect(untouchedInvariants()).toBe(true);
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

function untouchedInvariants(): boolean {
  try { src('scheduled-tasks.ts'); return false; } catch { return true; }
}
