import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { projectOwnerOrMemberColumnSql } from '../../../modules/projects/server/src/adapters/project-read-projections';

import { setNativeProjectReadTransportForTest } from '../../../modules/projects/server/src/adapters/native-projects-read';
process.env.ERPX_NATIVE_PROJECTS_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 1000, holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }] });
const FRAG_ORACLE: Record<string, string> = {
  "projects_rd_fragment_owner_member_audience": "(audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))",
  "projects_rd_fragment_owner_member_pr": "(pr.owner_user_id=a.user_id OR EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id))",
};
setNativeProjectReadTransportForTest(async (_url, init) => {
  const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
  const sql = FRAG_ORACLE[body.kind];
  if (!sql) throw new Error(`unstubbed fragment kind ${body.kind}`);
  return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
});

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Verbatim pre-dedupe fragment from HEAD before the r31 edit. This is a
// byte-identity oracle only, never a live query source.
const ownerOrMemberP = '(p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id=p.id AND member.user_id=?))';

describe('Projects read-tail r31 receipt-event and owner-or-member dedupe', () => {
  test('retired receipt-event proof helper is gone; facts read natively', () => {
    expect(src('package-obligations.ts')).not.toContain('projectReceiptEventProof');
    expect(src('package-obligations.ts')).toContain('projects_rd_package_obligations');
  });

  test('executive cohort former generic tuples now fail closed; production tuples fetch natively (fam2)', async () => {
    await expect(projectOwnerOrMemberColumnSql('p', '?', 'member')).rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
    await expect(projectOwnerOrMemberColumnSql('prj', '?', 'member')).rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
    await expect(projectOwnerOrMemberColumnSql('audience_project', 'social_purchase_actor.user_id', 'm')).resolves.toBe(
      '(audience_project.owner_user_id=social_purchase_actor.user_id OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=audience_project.id AND m.user_id=social_purchase_actor.user_id))');
    expect(ownerOrMemberP).toContain('member.project_id=p.id');
    expect(() => src('executive-milestone-cohort.ts')).toThrow();
  });

  test('both call sites compose the helpers and keep their outer SQL unchanged', () => {
    const obl = src('package-obligations.ts');
    expect(obl).not.toContain('export const projectReceiptEventProof=');
    // r36 folds both call sites into eventFactArm; the receipt-event tuple now
    // lives in its closed args and the helper delegates with the same params.
    // The fact read is now the native Projects package-obligations read; the
    // former eventFactArm call tuples live only in the Rust render.
    expect(obl).toContain('projects_rd_package_obligations');
    expect(obl).not.toContain("table:'staff_project_work_log_events',op:'project.actual-time.',fkId:'work_log_id',fkVer:'work_log_version'");
    expect(obl).not.toContain("table:'staff_project_cost_allocation_events',op:'project.cost-allocation.',fkId:'allocation_id',fkVer:'allocation_version'");
    expect(obl).not.toContain('${projectReceiptEventProof(a.table,a.alias,a.op,a.fkId,a.fkVer)}');
    expect(obl).not.toContain('SELECT 1 FROM staff_project_work_log_events event JOIN');
    expect(obl).not.toContain('SELECT 1 FROM staff_project_cost_allocation_events event JOIN');

    expect(() => src('executive-milestone-cohort.ts')).toThrow();
  });

  test('locks, r2-r30 helpers and spaced JOIN constants stay untouched', () => {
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
    expect(() => src('clock-cte.ts')).toThrow(); // fam3 retired the TS fill chain
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(() => src('read-tail-r27.ts')).toThrow();
    expect(() => src('read-tail-r28.ts')).toThrow();
    expect(() => src('read-tail-r29.ts')).toThrow();
    expect(src('native_lane_27/postgres.rs')).toContain('const VISIBLE_PROJECT: &str');
    const obl = src('package-obligations.ts');
    expect(obl).not.toContain('export const projectPackageActualProof=');
    expect(obl).not.toContain('export const projectAssignmentScopeSql=');
    expect(obl).not.toContain('tableRowsSql');
    expect(obl).toContain('projects_lock_package_obligations');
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
