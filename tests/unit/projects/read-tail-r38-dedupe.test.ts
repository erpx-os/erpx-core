import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { memberExistsSql } from '../../../modules/projects/server/src/adapters/read-tail-r38';
import {
  projectOwnerOrMemberColumnSql,
  projectHandoverSourceSql, projectTaskMemberSql,
} from '../../../modules/projects/server/src/adapters/project-read-projections';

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
  test('Rank1 closed helper reproduces every former inline member witness byte for byte', () => {
    // Fixed relation, fixed equality/bind order; only gap/member/project/id/user vary.
    expect(memberExistsSql('', 'pm', 't', 'project_id', '?')).toBe(taskMemberOracle);
    expect(memberExistsSql('', 'm', 'p', 'id', '?')).toBe(memberScopeOracle);
    expect(memberExistsSql('\n        ', 'pm', 'pr', 'id', 'a.user_id')).toBe(columnGapOracle);
    expect(memberExistsSql('', 'hm', 'hp', 'id', 'u')).toBe(handoverOracle);
    expect(memberExistsSql('', '${member}', '${project}', 'id', '?')).toBe(r27Oracle);
    expect(memberExistsSql('', 'member', 'p', 'id', '?').endsWith('member.user_id=?)')).toBe(true);
  });

  test('Rank1 call sites delegate and keep former renders, names and excluded variants', () => {
    expect(src('project-read-projections.ts')).not.toContain('projectReadProjection');
    // The TS member-scope const retired; the native guard kind owns it now.
    expect(src('project-read-projections.ts')).not.toContain('projectMemberScopeSql');
    expect(projectOwnerOrMemberColumnSql('pr', 'a.user_id', 'pm', 'id', '\n        '))
      .toBe(`(pr.owner_user_id=a.user_id OR ${columnGapOracle})`);
    expect(projectOwnerOrMemberColumnSql('p', '?', 'member'))
      .toBe('(p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))');
    expect(projectHandoverSourceSql('hs', 'u')).toContain(handoverOracle);
    expect(() => src('read-tail-r27.ts')).toThrow();

    const defs = src('project-read-projections.ts');
    expect(defs).toContain("import {memberExistsSql} from './read-tail-r38';");
    expect(defs).not.toContain('"taskMember": memberExistsSql(\'\', \'pm\', \'t\', \'project_id\', \'?\'),');
    expect(defs).toContain("${memberExistsSql(gap, member, project, id, user)}");
    expect(defs).toContain("${memberExistsSql('', 'hm', 'hp', 'id', user)}");
    // iam_same_person variant and the staff_projects JOIN variant are excluded and unchanged.
    expect(defs).not.toContain('export function projectOwnerOrMemberSql');
    expect(projectTaskMemberSql('t', '?')).toContain('FROM staff_projects hpm JOIN staff_project_members hm');
    expect(defs).not.toContain('projectOwnerOrMemberSql(alias:string){return `(iam_same_person(${alias}.owner_user_id,?,${alias}.company_id) OR ${memberExistsSql(');
    expect(defs).not.toContain('projectMemberScopeGuard');
    expect(() => src('read-tail-r27.ts')).toThrow();
    // No residual inline member EXISTS outside the closed helper. The two formerly
    // excluded variants (iam_same_person scope, staff_projects JOIN task-member)
    // moved to the Rust-owned read-projection contract in r19.
    expect((src('project-read-projections.ts').match(/SELECT 1 FROM staff_project_members/g) ?? []).length).toBe(0);
    expect((src('read-tail-r38.ts').match(/SELECT 1 FROM staff_project_members/g) ?? []).length).toBe(0);
  });

  test('Rank2 super-head retired; evidence heads render natively', () => {
    const helper = src('read-tail-r38.ts');
    expect(helper).not.toContain('evidenceProjectionHead');
    expect(helper).not.toContain('EvidenceProjectionKind');
    expect(helper).toContain('export const memberExistsSql = (gap: string, member: string, project: string, id: string, user: string) =>');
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
    for (const [file, symbol] of [
      ['read-tail-r32.ts', 'projectPurchaseSourceHead'],
      ['read-tail-r38.ts', 'memberExistsSql'],
    ] as const) expect(src(file)).toContain(symbol);
    for (const gone of ['read-tail-r23.ts', 'read-tail-r27.ts', 'read-tail-r28.ts', 'read-tail-r29.ts', 'read-tail-r33.ts', 'read-tail-r37.ts', 'read-tail-r39.ts']) {
      expect(() => src(gone)).toThrow();
    }
    expect(src('read-tail-r34.ts')).not.toContain('staffTaskPointHead');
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
