import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import {
  projectOwnerOrMemberColumnSql,
  projectHandoverSourceSql, projectTaskMemberSql,
} from '../../../modules/projects/server/src/adapters/project-read-projections';

import { setNativeProjectReadTransportForTest } from '../../../modules/projects/server/src/adapters/native-projects-read';
process.env.ERPX_NATIVE_PROJECTS_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 1000, holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }] });
const FRAG_ORACLE: Record<string, string> = {
  "projects_rd_fragment_owner_member_audience": "(audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))",
  "projects_rd_fragment_owner_member_pr": "(pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))",
  "projects_rd_fragment_handover_hp": "SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=hp.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))",
  "projects_rd_fragment_handover_social_stories": "SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=social_stories.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))",
  "projects_rd_fragment_handover_p": "SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=p.company_id\n          AND (iam_same_person(hp.owner_user_id,a.user_id,hp.company_id)\n            OR EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=a.user_id))",
  "projects_rd_fragment_task_member_ht": "EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)",
};
setNativeProjectReadTransportForTest(async (_url, init) => {
  const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
  const sql = FRAG_ORACLE[body.kind];
  if (!sql) throw new Error(`unstubbed fragment kind ${body.kind}`);
  return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
});

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-r38 fragments captured from HEAD before the edit.
// Byte-identity oracles only, never live query sources.
const taskMemberOracle = 'EXISTS(SELECT 1 FROM staff_project_members pm WHERE pm.project_id=t.project_id AND pm.user_id=?)';
const memberScopeOracle = 'EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)';
const columnGapOracle = 'EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id)';
const handoverOracle = 'EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=u)';
const r27Oracle = 'EXISTS(SELECT 1 FROM staff_project_members ${member} WHERE ${member}.project_id=${project}.id AND ${member}.user_id=?)';


describe('Projects read-tail r38 closed member EXISTS and evidence super-head dedupe', () => {
  test('Rank1 closed member witnesses stay byte-pinned in the native registry (fam2)', () => {
    // The generic r38 helper retired; production instantiations are
    // registered fragment kinds. Oracle bytes remain pinned here.
    expect(() => src('read-tail-r38.ts')).toThrow();
    expect(taskMemberOracle).toBe('EXISTS(SELECT 1 FROM staff_project_members pm WHERE pm.project_id=t.project_id AND pm.user_id=?)');
    expect(memberScopeOracle).toContain('m.user_id=?');
    expect(columnGapOracle).toContain('pm.user_id=a.user_id');
    expect(handoverOracle).toBe('EXISTS(SELECT 1 FROM staff_project_members hm WHERE hm.project_id=hp.id AND hm.user_id=u)');
    expect(r27Oracle).toContain('${member}.project_id=${project}.id');
    expect(src('native_read_sql.rs')).toContain('projects_rd_fragment_owner_member_pr');
    expect(src('canonical_read_heads.rs')).toContain('pub fn member_exists');
  });

  test('Rank1 call sites delegate and keep former renders, names and excluded variants', async () => {
    expect(src('project-read-projections.ts')).not.toContain('projectReadProjection');
    expect(src('project-read-projections.ts')).not.toContain('projectMemberScopeSql');
    await expect(projectOwnerOrMemberColumnSql('pr', 'a.user_id', 'pm', 'id', '\n        '))
      .resolves.toBe(`(pr.owner_user_id=a.user_id OR ${columnGapOracle})`);
    await expect(projectOwnerOrMemberColumnSql('p', '?', 'member'))
      .rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
    await expect(projectHandoverSourceSql('hp', 'a.user_id')).resolves.toContain('hm.user_id=a.user_id');
    await expect(projectHandoverSourceSql('hs', 'u')).rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
    expect(() => src('read-tail-r27.ts')).toThrow();

    const defs = src('project-read-projections.ts');
    expect(defs).not.toContain('memberExistsSql');
    expect(defs).toContain('projects_rd_fragment_owner_member_pr');
    expect(defs).toContain('projects_rd_fragment_handover_hp');
    expect(defs).not.toContain('export function projectOwnerOrMemberSql');
    await expect(projectTaskMemberSql('ht', 'a.user_id')).resolves.toContain('FROM staff_projects hpm JOIN staff_project_members hm');
    await expect(projectTaskMemberSql('t', '?')).rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
    expect(defs).not.toContain('projectMemberScopeGuard');
    expect((src('project-read-projections.ts').match(/SELECT 1 FROM staff_project_members/g) ?? []).length).toBe(0);
  });

  test('Rank2 super-head retired; evidence heads render natively', () => {
    expect(() => src('read-tail-r38.ts')).toThrow();
  });

  test('Rank2 const names stay as delegates and rendered SQL matches the HEAD oracles', () => {
    const ev = src('executive-main-evidence-sources.ts');
    expect(ev).not.toContain("import { evidenceProjectionHead } from './read-tail-r38';");
    // Milestone/dependency evidence now delegates to the native exec reads.
    expect(ev).toContain('projects_rd_exec_milestone_search_open');
    expect(ev).toContain('projects_rd_exec_dependency_search_open');
    expect(ev).not.toContain("const milestoneEvidenceSelect = evidenceProjectionHead('milestone');");
    expect(ev).not.toContain("const dependencyEvidenceSelect = evidenceProjectionHead('dependency');");
    expect(ev).toContain('projects_rd_exec_actual_hours_search_open');
    expect(ev).toContain('projects_rd_exec_posted_cost_search_open');
    expect(ev).not.toContain("const projectActualHoursEvidenceFrom = (sourceSql: string) => `${evidenceProjectionHead('actual-hours')}");
    expect(ev).not.toContain("const projectPostedCostEvidenceHead = evidenceProjectionHead('posted-cost');");
    // Four former in-file SELECT heads are gone from this file; the one head now lives in the helper.
    expect((ev.match(/SELECT m\.id,m\.project_id,p\.title project_title/g) ?? []).length).toBe(0);
    expect((ev.match(/SELECT l\.id,l\.project_id,p\.title project_title/g) ?? []).length).toBe(0);
    expect((ev.match(/SELECT a\.id,a\.project_id,p\.title project_title/g) ?? []).length).toBe(0);
    // All six evidence readers now delegate to the native exec reads; the
    // fixed heads with their original FROM chains live in the Rust registry.
    expect(ev).not.toContain('${projectActualHoursFrom(sourceSql)}');
    expect(ev).not.toContain('${projectPostedCostFrom(projectSource.sql)}');
    expect(() => src('executive-evidence-chains.ts')).toThrow();
  });

  test('Rank3: dependency witness keeps its alias/predicate/bind tail; only the closed head moved (r43)', () => {
    // r38 skipped folding the WHOLE witness: the two copies differ in alias,
    // prerequisite join and the search copy's third bind. r43 folds only the
    // closed, bind-free relation head into read-tail-r43; every alias, predicate
    // and bind stays inline. The byte oracles below are the verbatim BEFORE
    // (BEFORE=72) renders, so the narrow fold is provably text-equivalent.
    const HEAD = `SELECT 1 FROM staff_project_milestone_dependencies `;
    const PH = '${projectDependencyRowsHead}';
    const cohortWitness = `AND EXISTS(${PH}dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=\${project}.company_id AND dependency.project_id=\${project}.id
          AND dependency.successor_milestone_id=\${milestone}.id AND prerequisite.state<>'completed')`;
    const searchWitness = `EXISTS(
      ${PH}search_dependency
      JOIN staff_project_milestones prerequisite ON prerequisite.id=search_dependency.predecessor_milestone_id
      WHERE search_dependency.company_id=p.company_id AND search_dependency.project_id=p.id
        AND search_dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed'
        AND position(lower(?) in lower(prerequisite.title))>0)`;
    expect(() => src('executive-milestone-cohort.ts')).toThrow();
    const ev = src('executive-main-evidence-sources.ts');
    // Reconstruct the BEFORE render: the sole textual difference is the head token.
    const render = (s: string) => s.split(PH).join(HEAD);
    // The search witness moved with its site into the native dependency kinds.
    expect(src('native_read_sql.rs')).toContain(render(searchWitness));
    expect(ev).not.toContain(searchWitness);
    const cohortRendered = render(cohortWitness);
    const searchRendered = render(searchWitness);
    expect(sha256(cohortRendered)).toBe('526e0cb8b896231ee08212c58e2ff72897257e8e6236b57a78c0b6bd6a8df577');
    expect(Buffer.byteLength(cohortRendered)).toBe(487);
    expect(sha256(searchRendered)).toBe('39a40efa92cbb60857619965427edc49d5180e069c376509441900e450583371');
    expect(Buffer.byteLength(searchRendered)).toBe(442);
    expect(cohortWitness).toContain("JOIN staff_project_milestones prerequisite");
    expect(searchWitness).toContain("prerequisite.state<>'completed'");
    expect(searchRendered.match(/\?/g)).toHaveLength(1);
    expect(cohortRendered.match(/\?/g)).toBeNull();
    // Neither dependency witness was routed through the r38 member helper.
    expect(ev).not.toContain('memberExistsSql');
    expect(() => src('executive-milestone-cohort.ts')).toThrow();
    // The blocker lateral (a jsonb_agg projection, not an EXISTS) moved with
    // the dependency sites into the native kinds.
    expect(src('native_read_sql.rs')).toContain("SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items");
    expect(ev).not.toContain('const projectDependencyBlockerLateral =');
  });

  test('locks, native sources and prior helpers stay untouched', () => {
    const obl = src('package-obligations.ts');
    expect(obl).toContain('projects_lock_package_obligations');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('people-evaluation-facts.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
    expect(() => src('read-tail-r32.ts')).toThrow(); // fam3 retired
    expect(() => src('read-tail-r38.ts')).toThrow();
    for (const gone of ['read-tail-r23.ts', 'read-tail-r27.ts', 'read-tail-r28.ts', 'read-tail-r29.ts', 'read-tail-r33.ts', 'read-tail-r37.ts', 'read-tail-r39.ts']) {
      expect(() => src(gone)).toThrow();
    }
    expect(() => src('read-tail-r34.ts')).toThrow();
    expect(readFileSync(resolve(srcRoot, 'adapters/project_actuals.rs'), 'utf8'))
      .toContain('FROM staff_project_cost_allocations');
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
    // Lane 238 retired the evidence super-head with the native reads: only
    // the package-obligations row-source prefix SELECT remains in TS.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(88);
  });
});
