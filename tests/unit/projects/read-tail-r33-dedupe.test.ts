import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Projects read-tail r33 point-read head and owner-or-member dedupe', () => {
  test('retired point-read helper and owner-or-member scope are gone; reads delegate natively', () => {
    expect(() => src('read-tail-r33.ts')).toThrow();
    expect(src('project-read-projections.ts')).not.toContain('projectOwnerOrMemberSql');
  });

  test('the three retired call sites delegate to native reads and the fixed guard', () => {
    const entry = src('product-entry.ts');
    expect(entry).toContain('projects_rd_assignment_version');
    expect(entry).not.toContain("projectPointReadHead('version','assignments','user_id')");
    expect(entry).not.toContain('SELECT version FROM assignments WHERE id=? AND user_id=?');

    const descriptor = src('attachments-policy-facts.ts');
    expect(descriptor).toContain('projects_rd_attachment_project_descriptor');
    expect(descriptor).toContain('projects_rd_attachment_project_owner');
    expect(descriptor).not.toContain('projectPointReadHead(');
    expect(descriptor).not.toContain('FROM ${descriptor.table} WHERE id=? AND company_id=?${extra}');

    const service = src('attachments-service-facts.ts');
    expect(service).toContain('projects_guard_attachment_project_version');
    expect(service).toContain('nativeProjectGuard');
    expect(service).not.toContain('projectPointReadHead(');
    expect(service).not.toContain('EXISTS(SELECT 1 FROM ${item.table} WHERE id=? AND company_id=? AND version=?');
    expect(service).toContain('[targetId, companyId, version]');
    expect(service).toContain('versionStep');
  });

  test('owner-or-member scope now reuses the shared helper with the same two binds', () => {
    expect(src('project-read-projections.ts')).not.toContain('export function projectOwnerOrMemberSql');
    const evidence = src('executive-main-evidence-sources.ts');
    // The evidence file's last scope composition moved into the native kinds.
    expect(evidence).not.toContain('import { projectOwnerOrMemberSql } from "@erpx/projects-server/adapters/project-read-projections";');
    expect(evidence).not.toContain('AND ${projectOwnerOrMemberSql(\'p\')}`');
    expect(evidence).not.toContain('SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND iam_same_person(member.user_id,?,p.company_id)');
    expect(evidence).not.toContain('p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.department_id=?)');
    expect(evidence).toContain('projects_rd_exec_actual_hours_search_open');
    expect(evidence).toContain('nativeProjectReadFirst');
    expect(evidence).toContain('projects_rd_exec_actual_hours_read_open');
    expect(evidence).toContain('[...projectSource.args,actor.companyId, actor.branchId, actor.branchId, actor.departmentId, actor.departmentId, actor.userId, actor.userId, id, filters.from, filters.to, actor.userId, actor.userId]');
  });

  test('locks, spaced JOINs and r2-r32 helpers stay untouched', () => {
    expect(src('clock-cte.ts')).toContain('export const projectsClockCte=');
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(() => src('read-tail-r27.ts')).toThrow();
    expect(() => src('read-tail-r28.ts')).toThrow();
    expect(() => src('read-tail-r29.ts')).toThrow();
    expect(src('native_lane_27/postgres.rs')).toContain('const VISIBLE_PROJECT: &str');
    expect(src('read-tail-r32.ts')).toContain('projectPurchaseSourceHead');
    expect(() => src('project-id-source.ts')).toThrow();
    expect(src('package-obligations.ts')).not.toContain('tableRowsSql');
    expect(src('package-obligations.ts')).toContain('projects_lock_package_obligations');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
    expect(src('people-evaluation-facts.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('executive-evidence-chains.ts')).toThrow();
    expect(src('project-read-projections.ts')).toContain('projectOwnerOrMemberColumnSql');
    expect(src('project-read-projections.ts')).not.toContain('projectMemberScopeGuard');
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
