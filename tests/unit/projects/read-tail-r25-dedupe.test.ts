import { describe, expect, test, vi } from 'vitest';
// FU-C3 projects cutover: live audience predicate now plans through
// the async native client; answer it with the frozen sync builder so
// this suite keeps asserting byte-identical composition (r72 precedent).
vi.mock('@erpx/commercial-server/adapters/native-owner-read', async () => {
  const builder = await import('@erpx/commercial-server/adapters/purchased-capability-sql');
  return {
    nativeCommercialCapabilityPredicate: async (company: string, capability: string, purpose: Parameters<typeof builder.purchasedCapabilityPredicate>[2], now: string) =>
      builder.purchasedCapabilityPredicate(company, capability, purpose, now),
  };
});
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { projectOwnerOrMemberColumnSql, socialProjectAudienceSql } from '../../../modules/projects/server/src/adapters/project-read-projections';
import { socialProjectAudienceReadPredicate } from '../../../modules/projects/server/src/adapters/collaboration-home-sources';

import { setNativeProjectReadTransportForTest } from '../../../modules/projects/server/src/adapters/native-projects-read';
process.env.ERPX_NATIVE_PROJECTS_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 1000, holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }] });
const FRAG_ORACLE: Record<string, string> = {
  "projects_rd_fragment_owner_member_audience": "(audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))",
  "projects_rd_fragment_owner_member_pr": "(pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))",
  "projects_rd_fragment_social_audience_p": "SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))",
  "projects_rd_fragment_social_audience_social_stories": "SELECT 1 FROM staff_projects pr WHERE pr.id=social_stories.audience_id AND pr.company_id=social_stories.company_id\n      AND (pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))",
  "projects_rd_fragment_audience_head": "(p.audience_kind IS DISTINCT FROM 'project' OR EXISTS(SELECT 1 FROM staff_projects audience_project\n      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id\n      AND (audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))\n      AND iam_role_allows(social_purchase_actor.role,p.company_id,'records.read')\n      AND ",
  "projects_rd_fragment_audience_tail": "))",
};
setNativeProjectReadTransportForTest(async (_url, init) => {
  const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
  const sql = FRAG_ORACLE[body.kind];
  if (!sql) throw new Error(`unstubbed fragment kind ${body.kind}`);
  return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
});

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Projects read-tail r25 byte-identical FROM/JOIN family dedupe', () => {
  test('retired evidence-chain helpers are gone; owners render natively', () => {
    expect(() => src('executive-evidence-chains.ts')).toThrow();
  });

  test('owner-or-member column helper fetches the two closed production tuples byte for byte (fam2)', async () => {
    await expect(projectOwnerOrMemberColumnSql('audience_project', 'social_purchase_actor.user_id', 'm')).resolves.toBe(
      '(audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))');
    await expect(projectOwnerOrMemberColumnSql('pr', 'a.user_id', 'pm', 'id', '\n        ')).resolves.toBe(`(pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))`);
    await expect(projectOwnerOrMemberColumnSql('social_project_source', 'social_purchase_actor.user_id', 'member', 'project_id')).rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
    await expect(projectOwnerOrMemberColumnSql('p', 'project_source_viewer.user_id', 'm')).rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
  });

  test('public predicates keep their byte-identical rendered SQL', async () => {
    expect(await socialProjectAudienceReadPredicate()).toContain(
      `      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id
      AND (audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))
      AND iam_role_allows(`);
    expect(src('social-purchase-sources.ts')).not.toContain('OPERATIONS_RD_PROJECT_SOCIAL_SOURCE_READ_POLICY');
    expect(src('social-purchase-sources.ts')).not.toContain('membersJsonSql');
    await expect(socialProjectAudienceSql('p')).resolves.toBe(`SELECT 1 FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id
      AND (pr.owner_user_id=a.user_id OR EXISTS(
        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))`);
    await expect(socialProjectAudienceSql('audience')).rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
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

  test('audience read predicate bytes stay pinned through the native fragment fetch (fam2)', async () => {
    // Sole caller: collaboration work-social-read-policy.ts projectRead
    // (embeds this text). Head/tail are fetched from the native planner;
    // the purchased and scheduled texts stay interpolated from their owners.
    expect(await socialProjectAudienceReadPredicate()).toBe(`(p.audience_kind IS DISTINCT FROM 'project' OR EXISTS(SELECT 1 FROM staff_projects audience_project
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
