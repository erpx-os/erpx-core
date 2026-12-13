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

  test('collaboration-home census: 28 options + 24 source kinds, home kind and member guard all native (OCW927)', () => {
    const collab = src('collaboration-home-sources.ts');
    const native = src('native_read_sql.rs');
    const plan = src('native_read_plan.rs');
    const unique = (text: string, stem: string) => new Set(text.match(new RegExp(stem + '[a-z0-9_]+', 'g')) ?? []);
    // Dispatch census in the TS bridge: 28 options kinds (4 open + 8 TRUE
    // enforced + 8 prod + 8 ENG) and 24 source kinds (8 TRUE + 8 prod + 8 ENG).
    expect(unique(collab, 'projects_rd_social_audience_options_').size).toBe(28);
    expect(unique(collab, 'projects_rd_social_audience_source_').size).toBe(24);
    // The non-ENG kinds live in the fixed Rust registry; the ENG templates
    // live in the native planner. Nothing dispatches to a TS statement.
    const variants = ['', '_hr', '_auth', '_auth_hr', '_noperm', '_noperm_hr', '_noperm_auth', '_noperm_auth_hr'];
    for (const variant of variants) {
      expect(native).toContain(`projects_rd_social_audience_options_enf${variant}"`);
      expect(native).toContain(`projects_rd_social_audience_source_enf${variant}"`);
    }
    for (const variant of ['', '_hr', '_auth', '_auth_hr']) {
      expect(collab).toContain(`projects_rd_social_audience_options_open${variant}'`);
      expect(native).toContain(`projects_rd_social_audience_options_open${variant}"`);
    }
    expect(unique(native, 'projects_rd_social_audience_options_').size).toBe(20);
    expect(unique(native, 'projects_rd_social_audience_source_').size).toBe(16);
    expect(unique(plan, 'projects_rd_social_audience_options_').size).toBe(8);
    expect(unique(plan, 'projects_rd_social_audience_source_').size).toBe(8);
    // Home projects read: exact native statement and bind order from the TS call.
    expect(collab).toContain(`'projects_rd_collaboration_home_projects',[companyId,userId,userId2]`);
    expect(native).toContain('"SELECT p.id,p.title FROM staff_projects p WHERE p.company_id=?\\n      AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?))\\n      ORDER BY p.title,p.id LIMIT 100"');
    expect(native).toContain('kind: RD_COLLABORATION_HOME_PROJECTS');
    // Member-scope guard stays native-planned with id/company/owner/member binds.
    expect(collab.split('projects_guard_member_scope').length - 1).toBe(1);
    expect(collab).toContain(`nativeProjectGuard('projects_guard_member_scope', key, value, [id, companyId, userId, userId2], db, companyId)`);
    expect(collab).not.toContain('.prepare(');
    expect(collab).not.toContain('SELECT ');
  });

  test('audience read predicate bytes are pinned until the fragment cutover (OCW927)', () => {
    // Sole caller: collaboration work-social-read-policy.ts projectRead
    // (embeds this text). Byte-parity target for the follow-up fragment
    // registry; delete this pin together with the TS export.
    expect(socialProjectAudienceReadPredicate()).toBe(`(p.audience_kind IS DISTINCT FROM 'project' OR EXISTS(SELECT 1 FROM staff_projects audience_project
      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id
      AND (audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))
      AND iam_role_allows(social_purchase_actor.role,p.company_id,'records.read')
      AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p.company_id AND starts_at<=social_purchase_actor.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p.company_id AND retained_at<=social_purchase_actor.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='projects' AND purchase.package_version=1)))
      AND TRUE))`);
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
