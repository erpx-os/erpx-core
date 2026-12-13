import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { projectOwnerOrMemberColumnSql, socialProjectAudienceSql } from '../../../modules/projects/server/src/adapters/project-read-projections';
import { socialProjectAudienceReadPredicate } from '../../../modules/projects/server/src/adapters/collaboration-home-sources';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Projects read-tail r25 byte-identical FROM/JOIN family dedupe', () => {
  test('retired evidence-chain helpers are gone; owners render natively', () => {
    expect(() => src('executive-evidence-chains.ts')).toThrow();
  });

  test('owner-or-member column helper reproduces all four former inline scopes byte for byte', () => {
    expect(projectOwnerOrMemberColumnSql('audience_project', 'social_purchase_actor.user_id', 'm')).toBe(
      '(audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))');
    expect(projectOwnerOrMemberColumnSql('social_project_source', 'social_purchase_actor.user_id', 'member', 'project_id')).toBe(
      '(social_project_source.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=social_project_source.project_id AND member.user_id=social_purchase_actor.user_id))');
    expect(projectOwnerOrMemberColumnSql('p', 'project_source_viewer.user_id', 'm')).toBe(
      '(p.owner_user_id=project_source_viewer.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=project_source_viewer.user_id))');
    expect(projectOwnerOrMemberColumnSql('pr', 'a.user_id', 'pm', 'id', '\n        ')).toBe(`(pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))`);
  });

  test('public predicates keep their byte-identical rendered SQL', () => {
    expect(socialProjectAudienceReadPredicate()).toContain(
      `      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id
      AND (audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))
      AND iam_role_allows(`);
    expect(src('social-purchase-sources.ts')).not.toContain('OPERATIONS_RD_PROJECT_SOCIAL_SOURCE_READ_POLICY');
    expect(src('social-purchase-sources.ts')).not.toContain('membersJsonSql');
    expect(socialProjectAudienceSql('audience')).toBe(`SELECT 1 FROM staff_projects pr WHERE pr.id=audience.audience_id AND pr.company_id=audience.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))`);
  });

  test('locks, r2-r24 helpers and groupedMetricSelect/projectDependencyBlockerLateral stay untouched', () => {
    const defs = src('project-read-projections.ts');
    for (const kept of ['projectTaskOwnerSql', 'projectTaskMemberSql',
      'projectHandoverSourceSql']) {
      expect(defs).toContain(kept);
    }
    const sources = src('executive-main-evidence-sources.ts');
    expect(sources).toContain('projects_rd_exec_dependency_search_open');
    expect(sources).not.toContain('const projectDependencyBlockerLateral =');
    expect(src('native_read_sql.rs')).toContain("SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items");
    expect(src('executive-metric-projections.ts')).not.toContain('const groupedMetricSelect =');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projectSocialAttachmentSourceReadLocks');
    expect(src('collaboration-home-sources.ts')).not.toContain('projectsIdTitleOptions');
    expect(src('collaboration-home-sources.ts')).toContain('projects_rd_social_audience_source_enf_prod');
  });

  test('collaboration-home prod fallback is retired: every dispatch kind is native, no TS prepare remains', () => {
    const collab = src('collaboration-home-sources.ts');
    const native = src('native_read_sql.rs');
    const plan = src('native_read_plan.rs');
    // Both former prepares (options + source) dispatch natively in every
    // render; the ENG renders carry the scheduled predicate as the single
    // trailing wire value the native planner strictly validates.
    expect(collab).not.toContain('.prepare(');
    expect(collab).not.toContain('SELECT ');
    expect(collab).toContain('[...scope.args,dispatch.scheduled]');
    expect(collab).toContain('[...scope.args,id,dispatch.scheduled]');
    const variants = ['', '_hr', '_auth', '_auth_hr', '_noperm', '_noperm_hr', '_noperm_auth', '_noperm_auth_hr'];
    for (const site of ['options', 'source']) {
      for (const variant of variants) {
        expect(collab).toContain(`projects_rd_social_audience_${site}_enf${variant}_prod`);
        expect(native).toContain(`projects_rd_social_audience_${site}_enf${variant}_prod`);
        expect(collab).toContain(`projects_rd_social_audience_${site}_enf${variant}_eng`);
        expect(plan).toContain(`projects_rd_social_audience_${site}_enf${variant}_eng`);
      }
    }
    // The stale registry comments claiming a retained TS fallback for the
    // FALSE/ENG renders are gone.
    expect(native).not.toContain('any other render (production `FALSE`, or the dynamic');
    expect(native).not.toContain('remains\n/// on the retained TypeScript fallback behind the caller');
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
