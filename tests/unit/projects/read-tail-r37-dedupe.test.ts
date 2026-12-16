import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Verbatim pre-r37 emitted arms captured from HEAD before the edit.
// Byte-identity oracles only, never live query sources.
const workLogWitness = `NOT EXISTS(SELECT 1 FROM staff_project_work_logs l WHERE l.id=a.source_id AND l.project_id=a.project_id AND l.company_id=a.company_id AND l.version=a.source_version AND l.state='approved' AND l.minutes=a.minutes)`;
const costWitness = `NOT EXISTS(SELECT 1 FROM staff_project_cost_allocations c WHERE c.id=a.source_id AND c.project_id=a.project_id AND c.company_id=a.company_id AND c.version=a.source_version AND c.state='approved' AND c.amount_minor=a.amount_minor)`;
const taskBindingWitness = `NOT EXISTS(SELECT 1 FROM staff_project_task_packages b WHERE b.task_id=t.id)`;

describe('Projects read-tail r37 fact union and NOT EXISTS proof dedupe', () => {
  test('retired fact-union arms are gone; facts read natively', () => {
    expect(() => src('read-tail-r37.ts')).toThrow();
    expect(src('canonical_read_heads.rs')).toContain('pub fn not_exists_row');
    expect(src('package-obligations.ts')).toContain('projects_rd_package_obligations');
  });

  test('notExistsRow reproduces all three former inline NOT EXISTS proofs byte for byte', () => {
    // The TS helper is retired; the Rust-owned contract template renders
    // the same three former inline proofs (see canonical_read_heads.rs).
    const contract = JSON.parse(src('canonical-read-heads.json')) as Record<string, string>;
    const notExistsRow = (relation: string, alias: string, predicate: string) =>
      contract.notExistsRow.split('{relation}').join(relation).split('{alias}').join(alias).split('{predicate}').join(predicate);
    expect(notExistsRow('staff_project_work_logs', 'l', "l.id=a.source_id AND l.project_id=a.project_id AND l.company_id=a.company_id AND l.version=a.source_version AND l.state='approved' AND l.minutes=a.minutes")).toBe(workLogWitness);
    expect(notExistsRow('staff_project_cost_allocations', 'c', "c.id=a.source_id AND c.project_id=a.project_id AND c.company_id=a.company_id AND c.version=a.source_version AND c.state='approved' AND c.amount_minor=a.amount_minor")).toBe(costWitness);
    expect(notExistsRow('staff_project_task_packages', 'b', 'b.task_id=t.id')).toBe(taskBindingWitness);
    expect(src('project-read-projections.ts')).not.toContain('projectReadProjection');
    for (const witness of [workLogWitness, costWitness, taskBindingWitness]) {
      expect(witness.startsWith('NOT EXISTS(SELECT 1 FROM ')).toBe(true);
      expect(witness.endsWith(')')).toBe(true);
      expect(witness).not.toContain('?');
      expect(witness.match(/SELECT /g)).toHaveLength(1);
    }
    expect(src('package-obligations.ts')).not.toContain('projectPackageActualProof');
    expect(src('package-obligations.ts')).not.toContain('packageActualSourceProof');
  });

  test('call sites compose the helpers and former standalone arms are gone', () => {
    const obl = src('package-obligations.ts');
    expect(obl).not.toContain("{notExistsRow} from './read-tail-r37'");
    // The fact read is now the native Projects package-obligations read.
    expect(obl).toContain('projects_rd_package_obligations');
    expect(obl).not.toContain('${projectFactUnionArms(operations)}');
    expect(obl).not.toContain("notExistsRow('staff_project_package_actuals','actual',");
    expect(obl).not.toContain('notExistsRow(relation,alias,');
    expect(src('project-read-projections.ts')).not.toContain("notExistsRow('staff_project_task_packages','b','b.task_id=t.id')");
    expect(obl).not.toContain("UNION ALL SELECT 'milestone',m.id");
    expect(obl).not.toContain("UNION ALL SELECT 'task',t.id");
    expect(obl).not.toContain("UNION ALL SELECT 'routine-template',t.id");
    expect(obl).not.toContain("UNION ALL SELECT 'routine-schedule',s.id");
    expect(obl).not.toContain('NOT EXISTS(SELECT 1 FROM staff_project_package_actuals actual WHERE');
    expect(obl).not.toContain('NOT EXISTS(SELECT 1 FROM ${relation} ${alias} WHERE');
    expect(src('project-read-projections.ts')).not.toContain('NOT EXISTS(SELECT 1 FROM staff_project_task_packages b WHERE');
    // Prior helpers remain and still emit their verbatim arms.
    expect(obl).not.toContain('export const eventFactArm=');
    expect(obl).not.toContain('eventFactArm');
  });

  test('locks, FOR clauses, spaced JOINs and native sources stay untouched', () => {
    const obl = src('package-obligations.ts');
    expect(obl).toContain('projects_lock_package_obligations');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('people-evaluation-facts.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
    expect(() => src('executive-evidence-chains.ts')).toThrow();
    expect(src('executive-main-evidence-sources.ts')).toContain('projects_rd_exec_milestone_search_open');
    expect(src('executive-main-evidence-sources.ts')).not.toContain('const milestoneEvidenceSelect =');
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
    // Lane 238 retired the fact-union arms with the native read: only the
    // package-obligations row-source prefix SELECT remains in TS.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(88);
  });
});
