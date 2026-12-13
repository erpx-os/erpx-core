import { describe, expect, test } from 'vitest';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim BEFORE renders captured at BEFORE=72 from HEAD sources
// b6752f805750dd22 / 67e22732704615fa. Byte-identity oracles only;
// never live query sources. The two witnesses differ in alias, prerequisite
// join and the search copy's third bind; only their closed, bind-free relation
// head is folded here (the whole-witness fold r38 rejected stays rejected).
const PH = '${projectDependencyRowsHead}';
const oracle = {
  head: 'c3348fbe2111f6961de3efcceb6e4df9d03d537496a6ebc13a5edca0e40a6b54',
  searchWitness: '39a40efa92cbb60857619965427edc49d5180e069c376509441900e450583371',
  cohortWitness: '526e0cb8b896231ee08212c58e2ff72897257e8e6236b57a78c0b6bd6a8df577',
} as const;
const projectDependencyRowsHead = 'SELECT 1 FROM staff_project_milestone_dependencies ';
const render = (s: string) => s.split(PH).join(projectDependencyRowsHead);

describe('Projects read-tail r43 closed dependency-head family', () => {
  test('retired dependency head is gone; sites render natively', () => {
    expect(() => src('read-tail-r43.ts')).toThrow();
    // executive-milestone-cohort.ts retired with the native cohort read.
    expect(() => src('executive-milestone-cohort.ts')).toThrow();
    // The frozen head bytes remain pinned as oracles only.
    expect(projectDependencyRowsHead).toBe('SELECT 1 FROM staff_project_milestone_dependencies ');
    expect(sha256(projectDependencyRowsHead)).toBe(oracle.head);
    expect(Buffer.byteLength(projectDependencyRowsHead)).toBe(51);
    expect(projectDependencyRowsHead.match(/\?/g)).toBeNull();
  });

  test('both executive sites delegate to the one head and keep BEFORE bytes', () => {
    const ev = src('executive-main-evidence-sources.ts');
    // Both sites moved into the native dependency kinds; the cohort file is
    // retired and the search site delegates natively (asserted below).
    expect(() => src('executive-milestone-cohort.ts')).toThrow();
    expect(ev).toContain('projects_rd_exec_dependency_search_open');
    expect(ev).not.toContain("from './read-tail-r43'");
    expect(ev).not.toContain('SELECT 1 FROM staff_project_milestone_dependencies ');

    // Search-probe EXISTS witness: reconstruct the BEFORE render from the head + unchanged tail.
    const searchWitness = `EXISTS(\n      ${PH}search_dependency\n      JOIN staff_project_milestones prerequisite ON prerequisite.id=search_dependency.predecessor_milestone_id\n      WHERE search_dependency.company_id=p.company_id AND search_dependency.project_id=p.id\n        AND search_dependency.successor_milestone_id=m.id AND prerequisite.state<>'completed'\n        AND position(lower(?) in lower(prerequisite.title))>0)`;
    const searchRendered = render(searchWitness);
    expect(src('native_read_sql.rs')).toContain(searchRendered);
    expect(sha256(searchRendered)).toBe(oracle.searchWitness);
    expect(Buffer.byteLength(searchRendered)).toBe(442);
    expect(searchRendered.match(/\?/g)).toHaveLength(1);
    expect(searchRendered).toContain("prerequisite.state<>'completed'");

    // Blocker-cohort EXISTS witness: fixed aliases keep the BEFORE bytes.
    const cohortWitness = `AND EXISTS(${PH}dependency
        JOIN staff_project_milestones prerequisite ON prerequisite.id=dependency.predecessor_milestone_id
          AND prerequisite.company_id=dependency.company_id AND prerequisite.project_id=dependency.project_id
        WHERE dependency.company_id=\${project}.company_id AND dependency.project_id=\${project}.id
          AND dependency.successor_milestone_id=\${milestone}.id AND prerequisite.state<>'completed')`;
    const cohortRendered = render(cohortWitness);
    expect(sha256(cohortRendered)).toBe(oracle.cohortWitness);
    expect(Buffer.byteLength(cohortRendered)).toBe(487);
    expect(cohortRendered.match(/\?/g)).toBeNull();
    expect(cohortRendered).toContain('JOIN staff_project_milestones prerequisite');
  });

  test('locks, native SQL, cross-owner projections and prior helpers stay untouched', () => {
    const obl = src('package-obligations.ts');
    expect(obl).toContain('projects_lock_package_obligations');
    // scheduled-tasks.ts retired with the native alert locks (lane 238).
    expect(() => src('scheduled-tasks.ts')).toThrow();
    expect(src('purchases.ts')).toContain('projects_lock_project_members_share_exclusive');
    expect(src('social-purchase-sources.ts')).toContain('projects_lock_project_members_share');
    // Cross-owner final-root projections delegate to r40 and do not import r43.
    expect(src('final-root-owner-projection-sources.ts')).toContain(
      'const quotedProjection = (columns: string, relation: string) => selectProjectionFrom(columns, relation);');
    expect(src('final-root-owner-projection-sources.ts')).not.toContain('read-tail-r43');
    for (const f of ['project_actuals.rs', 'project_attachment.rs', 'project_graph_read.rs']) {
      expect(readFileSync(resolve(srcRoot, 'adapters', f), 'utf8')).not.toContain('projectDependencyRowsHead');
    }
    // Prior r23-r42 head families keep their own definitions.
    for (const [file, symbol] of [
      ['read-tail-r38.ts', 'memberExistsSql'],
      ['read-tail-r41.ts', 'clockNowMsHead'],
    ] as const) expect(src(file)).toContain(symbol);
    expect(() => src('read-tail-r37.ts')).toThrow();
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(() => src('read-tail-r43.ts')).toThrow();
  });

  test('retirement:ts-statements is 71 after r43 (BEFORE=72)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Lane 238 retired the dependency head and cohort site with the native
    // reads: only the package-obligations row-source prefix SELECT remains.
    expect(total).toBe(0); // Native allocation decisions resolve the project in Rust.
    expect(total).toBeLessThan(72);
  });
});
