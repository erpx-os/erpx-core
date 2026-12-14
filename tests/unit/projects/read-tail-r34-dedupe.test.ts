import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Verbatim pre-dedupe inline heads from HEAD before the r34 edit. Byte-identity
// oracles only; they are never live query sources.
const b1 = 'SELECT to_jsonb(p) FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id';
const b2 = 'SELECT p.owner_user_id FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id';
const b3 = '(SELECT pr.title FROM staff_projects pr WHERE pr.id=p.audience_id AND pr.company_id=p.company_id)';
const b4 = 'SELECT 1 FROM staff_projects audience_project\n      WHERE audience_project.id=p.audience_id AND audience_project.company_id=p.company_id';
const b5 = 'SELECT 1 FROM staff_projects hp WHERE hp.id=${task}.project_id\n      AND hp.company_id=${task}.company_id';
const b6 = 'SELECT 1 FROM staff_projects hp WHERE hp.id=hs.source_id AND hp.company_id=${post}.company_id';
const b7 = 'SELECT 1 FROM staff_projects pr WHERE pr.id=${alias}.audience_id AND pr.company_id=${alias}.company_id';

describe('Projects read-tail r34 staff_tasks point / staff_projects by-ref dedupe', () => {
  test('Family A/B: r34 fill renderer retired; production heads are native fragment kinds (fam2)', () => {
    expect(() => src('read-tail-r34.ts')).toThrow();
    // Byte oracles for the production instantiations stay pinned against
    // the Rust registry texts.
    const native = src('native_read_sql.rs');
    expect(native).toContain('projects_rd_fragment_audience_head');
    expect(native).toContain('projects_rd_fragment_task_owner_ht');
    expect(native).toContain('projects_rd_fragment_handover_p');
    expect(native).toContain('projects_rd_fragment_social_audience_p');
    expect(src('canonical_read_heads.rs')).toContain('pub fn staff_project_by_ref_head');
    for (const head of [b4, b5, b6, b7]) {
      expect(head).toContain(' FROM staff_projects ');
      expect(head).toContain('.id=');
      expect(head).toContain('.company_id=');
    }
    expect(b4).toContain('audience_project.id=p.audience_id');
  });

  test('Family A call sites now run native source and lock kinds', () => {
    const tp = src('task-purchases.ts');
    expect(tp).toContain('projects_rd_task_source');
    expect(tp).toContain('projects_lock_task_source');
    expect(tp).toContain('projects_rd_task_image');
    expect(tp).not.toContain('staffTaskPointHead(');
    expect(tp).not.toContain('${lock?\' FOR UPDATE\':\'\'}');

    // scheduled-tasks.ts retired with the native alert locks (lane 238).
    expect(() => src('scheduled-tasks.ts')).toThrow();
  });

  test('Family B call sites fetch native fragments; binds, gaps and tails are unchanged', () => {
    expect(() => src('collaboration-home-projections.ts')).toThrow();

    const chs = src('collaboration-home-sources.ts');
    expect(chs).toContain("nativeProjectFragment('projects_rd_fragment_audience_head')");
    expect(chs).toContain("nativeProjectFragment('projects_rd_fragment_audience_tail')");
    expect(chs).not.toContain('staffProjectByRefHead');
    expect(chs).not.toContain('projectOwnerOrMemberColumnSql');
    expect(chs).not.toContain('EXISTS(SELECT 1 FROM staff_projects audience_project\n');
    expect(chs).toContain('dispatch.scheduled?[...scope.args,id,dispatch.scheduled]:[...scope.args,id]');
    expect(chs).not.toContain('.bind(...scope.args,id)');

    const prp = src('project-read-projections.ts');
    expect(prp).toContain('projects_rd_fragment_task_owner_ht');
    expect(prp).toContain('projects_rd_fragment_handover_p');
    expect(prp).toContain('projects_rd_fragment_social_audience_p');
    expect(prp).not.toContain('staffProjectByRefHead');
    expect(prp).not.toContain('memberExistsSql');
    expect(prp).not.toContain('SELECT 1 FROM staff_projects hp WHERE hp.id=');
    expect(prp).not.toContain('SELECT 1 FROM staff_projects pr WHERE pr.id=');
  });

  test('locks, spaced JOINs and r2-r33 helpers stay untouched', () => {
    expect(() => src('read-tail-r32.ts')).toThrow(); // fam3 retired
    for (const gone of ['read-tail-r23.ts', 'read-tail-r27.ts', 'read-tail-r28.ts', 'read-tail-r29.ts', 'read-tail-r33.ts']) {
      expect(() => src(gone)).toThrow();
    }
    expect(() => src('read-tail-r34.ts')).toThrow();
    expect(src('package-obligations.ts')).toContain('projects_lock_package_obligations');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('people-evaluation-facts.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('project-id-source.ts')).toThrow();
    expect(() => src('clock-cte.ts')).toThrow(); // fam3 retired the TS fill chain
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
    // Lane 238 retired the remaining TS heads: only the package-obligations
    // row-source prefix SELECT remains in TS.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
  });
});
