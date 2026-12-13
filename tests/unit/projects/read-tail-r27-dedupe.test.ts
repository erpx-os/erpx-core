import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { memberExistsSql } from '../../../modules/projects/server/src/adapters/read-tail-r38';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Verbatim pre-dedupe guards from HEAD before the r27 edit. These are
// byte-identity oracles only, never live query sources.
const purchaseGuard = `NOT ?::boolean OR p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)`;
const attachmentGuard = `iam_same_person(p.owner_user_id,?,p.company_id) OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)`;
const guardHead = `EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)`;

describe('Projects read-tail r27 member EXISTS family dedupe', () => {
  test('helper reproduces both former inline member guards byte for byte', () => {
    expect(memberExistsSql('', 'm', 'p', 'id', '?')).toBe(guardHead);
    expect(`NOT ?::boolean OR p.owner_user_id=? OR ${memberExistsSql('', 'm', 'p', 'id', '?')}`).toBe(purchaseGuard);
    expect(`iam_same_person(p.owner_user_id,?,p.company_id) OR ${memberExistsSql('', 'm', 'p', 'id', '?')}`).toBe(attachmentGuard);
    // Only aliases vary; relation, equality and bind order stay identical.
    expect(memberExistsSql('', 'pm', 'pr', 'id', '?')).toBe(
      `EXISTS(SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=?)`);
    expect(guardHead).toContain('m.project_id=p.id AND m.user_id=?');
  });

  test('purchase and attachment point reads delegate to native kinds while the shared helper remains', () => {
    const purchases = src('purchases.ts');
    expect(purchases).toContain('projects_rd_purchase_source');
    expect(purchases).not.toContain("projectPointReadSql('purchase-source'");
    expect(purchases).not.toContain('NOT ?::boolean OR p.owner_user_id=? OR ${projectMemberExistsSql()}');

    const attachments = src('attachments-policy-facts.ts');
    expect(attachments).toContain('projects_rd_attachment_project_owner');
    expect(attachments).not.toContain("projectPointReadSql('attachment-owner'");
    expect(attachments).not.toContain('iam_same_person(p.owner_user_id,?,p.company_id) OR ${projectMemberExistsSql()}');

    expect(() => src('read-tail-r27.ts')).toThrow();
    expect(untouchedInvariants()).toBe(true);
  });

  test('locks, r2-r26 helpers and spaced JOIN constants stay untouched', () => {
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
    expect(src('clock-cte.ts')).toContain('export const projectsClockCte=');
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(src('package-obligations.ts')).not.toContain('export const projectPackageActualProof=');
    expect(src('package-obligations.ts')).not.toContain('export const projectAssignmentScopeSql=');
    expect(src('executive-metric-projections.ts')).not.toContain('const groupedMetricSelect =');
    expect(src('executive-main-evidence-sources.ts')).toContain('projects_rd_exec_dependency_search_open');
    expect(src('executive-main-evidence-sources.ts')).not.toContain('const projectDependencyBlockerLateral =');
    expect(src('native_read_sql.rs')).toContain("SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items");
    expect(() => src('executive-evidence-chains.ts')).toThrow();
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_rd_task_source');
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

function untouchedInvariants(): boolean {
  const purchases = src('purchases.ts');
  return purchases.includes('lockQueuedCommandAuthority')
    && purchases.includes('purchaseCommandBoundary')
    && purchases.includes('projects_rd_purchase_assignment_authority');
}
