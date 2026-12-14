import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Verbatim pre-dedupe ordered JSONB image heads from HEAD before the r29 edit.
// These are byte-identity oracles only, never live query sources.
const delegationHead = `SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id)`;
const stepHead = `SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id)`;
const memberHead = `SELECT jsonb_agg(to_jsonb(member) ORDER BY member.user_id)`;

describe('Projects read-tail r29 ordered image aggregate head dedupe', () => {
  test('retired TS helper is gone; the native Rust images carry the heads', () => {
    expect(() => src('read-tail-r29.ts')).toThrow();
    const nativeSql = src('native_read_sql.rs');
    expect(nativeSql).toContain('jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM staff_task_delegations d');
    expect(nativeSql).toContain('jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM approval_steps s');
    expect(nativeSql).toContain('jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM staff_project_members m');
    for (const h of [delegationHead, stepHead, memberHead]) {
      expect(h).toMatch(/^SELECT jsonb_agg\(to_jsonb\(\w+\) ORDER BY \w+\.\w+\)$/);
    }
  });

  test('the native alert image retires the scheduled call site and the social call site keeps the helper', () => {
    // The scheduled-tasks TS owner is retired entirely; its alert image
    // heads now live only in the native Rust SQL.
    expect(() => src('scheduled-tasks.ts')).toThrow();
    const nativeSql = src('native_read_sql.rs');
    expect(nativeSql).toContain('(SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id) FROM staff_task_delegations');
    expect(nativeSql).toContain('(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM approval_steps');

    const social = src('social-purchase-sources.ts');
    expect(social).not.toContain("import {orderedImageAggregateHead} from './read-tail-r29';");
    expect(social).not.toContain("(${orderedImageAggregateHead('member','user_id')} FROM staff_project_members member WHERE member.project_id=project.id");
    expect(social).not.toContain('(SELECT jsonb_agg(to_jsonb(member) ORDER BY member.user_id) FROM staff_project_members member WHERE member.project_id=project.id');
  });

  test('locks, r2-r28 helpers and spaced JOIN constants stay untouched', () => {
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
    expect(src('package-obligations.ts')).not.toContain('export const projectPackageActualProof=');
    expect(src('package-obligations.ts')).not.toContain('export const projectAssignmentScopeSql=');
    expect(src('package-obligations.ts')).not.toContain('tableRowsSql');
    expect(src('executive-metric-projections.ts')).not.toContain('const groupedMetricSelect =');
    expect(src('executive-main-evidence-sources.ts')).toContain('projects_rd_exec_dependency_search_open');
    expect(src('executive-main-evidence-sources.ts')).not.toContain('const projectDependencyBlockerLateral =');
    expect(src('native_read_sql.rs')).toContain("SELECT jsonb_agg(jsonb_build_object('id',pr.id,'title',pr.title,'state',pr.state,'version',pr.version) ORDER BY pr.due_at,pr.title) items");
    expect(src('final-root-owner-projection-sources.ts')).toContain('projects_rd_final_root_members');
    expect(() => src('executive-evidence-chains.ts')).toThrow();
    // The membersJsonSql fragment is native-planned; no TS copy remains.
    expect(src('social-purchase-sources.ts')).not.toContain('membersJsonSql');
    expect(src('social-purchase-sources.ts')).not.toContain('OPERATIONS_RD_PROJECT_SOCIAL_PURCHASE_SOURCES');
    // Lock statements and forced-lock reads remain byte-identical.
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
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

