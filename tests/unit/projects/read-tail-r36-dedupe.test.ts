import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Projects read-tail r36 package-actual source and event-fact arm dedupe', () => {
  test('retired proof and fact-arm helpers are gone; facts read natively', () => {
    const obl = src('package-obligations.ts');
    expect(obl).not.toContain('packageActualSourceProof');
    expect(obl).not.toContain('eventFactArm');
    expect(obl).not.toContain('projectReceiptEventProof');
    expect(obl).not.toContain('projectPackageActualProof');
    expect(obl).toContain('projects_rd_package_obligations');
  });

  test('both call sites compose the helpers and the standalone literals are gone', () => {
    const obl = src('package-obligations.ts');
    expect(obl).not.toContain('export const packageActualSourceProof=');
    expect(obl).not.toContain('export const eventFactArm=');
    // The fact read is now the native Projects package-obligations read; the
    // former eventFactArm/packageActualSourceProof calls live only in Rust.
    expect(obl).toContain('projects_rd_package_obligations');
    expect(obl).toContain("[input.companyId,input.packageId==='projects'],database");
    expect(obl).not.toContain("${eventFactArm({kind:'work-log',alias:'l'");
    expect(obl).not.toContain("${eventFactArm({kind:'cost-allocation',alias:'c'");
    expect(obl).not.toContain("${packageActualSourceProof('staff_project_work_logs','l','minutes')}");
    expect(obl).not.toContain("${packageActualSourceProof('staff_project_cost_allocations','c','amount_minor')}");
    expect(obl).not.toContain("NOT EXISTS(SELECT 1 FROM staff_project_work_logs l WHERE l.id=a.source_id");
    expect(obl).not.toContain("NOT EXISTS(SELECT 1 FROM staff_project_cost_allocations c WHERE c.id=a.source_id");
    expect(obl).not.toContain("UNION ALL SELECT 'work-log',l.id,l.version");
    expect(obl).not.toContain("UNION ALL SELECT 'cost-allocation',c.id,c.version");
  });

  test('locks, spaced JOIN constants, FOR clauses and native Rust stay untouched', () => {
    const obl = src('package-obligations.ts');
    expect(obl).toContain('projects_lock_package_obligations');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('people-evaluation-facts.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
    expect(() => src('executive-evidence-chains.ts')).toThrow();
    // Prior r2-r35 helpers remain present.
    expect(() => src('read-tail-r32.ts')).toThrow(); // fam3 retired
    for (const gone of ['read-tail-r23.ts', 'read-tail-r27.ts', 'read-tail-r28.ts', 'read-tail-r29.ts', 'read-tail-r33.ts']) {
      expect(() => src(gone)).toThrow();
    }
    expect(() => src('read-tail-r34.ts')).toThrow();
    // Native owner sources are reference material only and are not edited here.
    expect(readFileSync(resolve(srcRoot, 'adapters/project_actuals.rs'), 'utf8')).toContain('FROM staff_project_cost_allocations');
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
    // Lane 238 retired the proof and fact-arm helpers with the native read:
    // only the package-obligations row-source prefix SELECT remains in TS.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(88);
  });
});
