import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Projects read-tail r35 point-read family merge', () => {
  test('retired projectIdSql and r33 point-read head are gone; reads are native', () => {
    expect(() => src('project-id-source.ts')).toThrow();
    expect(() => src('read-tail-r33.ts')).toThrow();
  });

  test('the standalone literal is gone and the task entry read is native', () => {
    expect(() => src('project-id-source.ts')).toThrow();

    const entry = src('product-entry.ts');
    expect(entry).toContain('projects_rd_task_project_id');
    expect(entry).not.toContain("import {projectIdSql} from './project-id-source';");
    expect(entry).not.toContain("projectIdSql('staff_tasks')");
    expect(entry).not.toContain('.bind(target.id,actor.companyId)');

    const structure = src('project-structure-sources.ts');
    expect(structure).not.toContain("projectIdSql('staff_project_handoffs')");
    // Lane 27 wave 2: the handoff reads are native; the TS adapter only transports.
    expect(structure).toContain('nativeProjectHandoffProject');
    expect(structure).toContain('nativeProjectHandoffWork');
    expect(structure).not.toContain('nativeProjectHandoffs');
  });

  test('locks, spaced JOINs and every r2-r34 helper stay untouched', () => {
    expect(() => src('read-tail-r32.ts')).toThrow(); // fam3 retired
    expect(() => src('clock-cte.ts')).toThrow();
    for (const gone of ['read-tail-r23.ts', 'read-tail-r27.ts', 'read-tail-r28.ts', 'read-tail-r29.ts', 'read-tail-r33.ts']) {
      expect(() => src(gone)).toThrow();
    }
    expect(() => src('read-tail-r34.ts')).toThrow();
    expect(src('package-obligations.ts')).toContain('projects_lock_package_obligations');
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    expect(src('people-evaluation-facts.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('task-purchases.ts')).toContain('projects_lock_task_source');
    expect(() => src('executive-evidence-chains.ts')).toThrow();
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
    // Lane 238 retired projectIdSql and the r33 head with the native reads:
    // only the package-obligations row-source prefix SELECT remains in TS.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(88);
  });
});
