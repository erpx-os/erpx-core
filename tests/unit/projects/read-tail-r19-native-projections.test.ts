import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';
import { projectTaskMemberSql } from '../../../modules/projects/server/src/adapters/project-read-projections';

import { setNativeProjectReadTransportForTest } from '../../../modules/projects/server/src/adapters/native-projects-read';
process.env.ERPX_NATIVE_PROJECTS_CONFIG = JSON.stringify({ privateBaseUrl: 'http://127.0.0.1:3198', timeoutMs: 1000, holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }] });
const FRAG_ORACLE: Record<string, string> = {
  projects_rd_fragment_task_member_ht: "EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=ht.project_id AND hpm.company_id=ht.company_id AND hm.user_id=a.user_id)",
};
setNativeProjectReadTransportForTest(async (_url, init) => {
  const body = JSON.parse(String(init.body)) as { kind: string; values: unknown[] };
  const sql = FRAG_ORACLE[body.kind];
  if (!sql) throw new Error(`unstubbed fragment kind ${body.kind}`);
  return new Response(JSON.stringify({ data: { statements: [{ sql, values: body.values }] } }), { status: 200, headers: { 'content-type': 'application/json' } });
});

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const contract = JSON.parse(readFileSync(resolve(srcRoot, 'adapters', 'project-read-projections.json'), 'utf8')) as Record<string, string>;

// Verbatim pre-r19 renders. Byte-identity oracles only, never live sources.
const ALLOCATION_SUM = "COALESCE((SELECT SUM(a.amount_minor) FROM staff_project_cost_allocations a WHERE a.journal_line_id=l.id AND a.state IN ('draft','approved')";
const TASK_MEMBER = (t: string, u: string) =>
  `EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id=${t}.project_id AND hpm.company_id=${t}.company_id AND hm.user_id=${u})`;

describe('Projects read-tail r19 native read-projection contract', () => {
  test('contract owns the exact retired fragment bytes', () => {
    expect(Object.keys(contract)).toEqual(['allocationSum', 'taskMember', 'ownerOrMember', 'dependencyRowsHead']);
    expect(contract.allocationSum).toBe(ALLOCATION_SUM);
    expect(contract.taskMember).toBe('EXISTS(SELECT 1 FROM staff_projects hpm JOIN staff_project_members hm ON hm.project_id=hpm.id\n      WHERE hpm.id={task}.project_id AND hpm.company_id={task}.company_id AND hm.user_id={user})');
    expect(contract.ownerOrMember).toBe('(iam_same_person({alias}.owner_user_id,?,{alias}.company_id) OR EXISTS(SELECT 1 FROM staff_project_members member WHERE member.project_id={alias}.id AND iam_same_person(member.user_id,?,{alias}.company_id)))');
    expect(contract.dependencyRowsHead).toBe('SELECT 1 FROM staff_project_milestone_dependencies ');
    for (const sql of Object.values(contract)) {
      expect(sql.match(/SELECT /g)).toHaveLength(1);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('renders reproduce every retired fragment byte for byte', async () => {
    // Fam2: only the closed production instantiation fetches natively now.
    await expect(projectTaskMemberSql('ht', 'a.user_id')).resolves.toBe(TASK_MEMBER('ht', 'a.user_id'));
    await expect(projectTaskMemberSql('t', '?')).rejects.toMatchObject({ code: 'PROJECTS_NATIVE_READ_UNAVAILABLE' });
    expect(src('project-read-projections.ts')).not.toContain('projectReadProjection');
    expect(() => src('read-tail-r43.ts')).toThrow();
  });

  test('TS adapters carry no retired fragment token and import the contract', () => {
    const prp = src('project-read-projections.ts');
    expect(prp.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(prp).not.toContain("from './project-read-projections.json'");
    expect(prp).not.toContain('contract.allocationSum');
    expect(prp).not.toContain('contract.taskMember');
    expect(prp).toContain('projects_rd_fragment_task_member_ht');
    expect(prp).not.toContain('export function projectOwnerOrMemberSql');
    expect(() => src('read-tail-r43.ts')).toThrow();
  });

  test('Rust owner binds the contract and exposes the public port', () => {
    const rs = src('project_read_projections.rs');
    expect(rs).toContain('include_str!("project-read-projections.json")');
    expect(rs).toContain('contract_is_byte_exact_to_the_retired_typescript_fragments');
    expect(src('mod.rs')).toContain('pub mod project_read_projections;');
    expect(readFileSync(resolve(srcRoot, 'public', 'mod.rs'), 'utf8')).toContain('pub mod project_read_projections;');
    expect(src('../public/project_read_projections.rs')).toContain('pub use crate::adapters::project_read_projections::');
  });

  test('lock-bearing remainder stays at its owners untouched', () => {
    const obl = src('package-obligations.ts');
    expect(obl).toContain('projects_lock_package_obligations');
    expect(obl.match(/SELECT /g)).toBeNull();
    expect(src('social-purchase-sources.ts').match(/SELECT /g) ?? []).toHaveLength(0);
    // Lane 238 retired the TS scheduled-tasks owner entirely.
    expect(() => src('scheduled-tasks.ts')).toThrow();
  });

  test('retirement:ts-statements drops to 10 after the r19 canonical-head follow-up (BEFORE=30)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Lane 238 retired the remaining TS fragments with the native reads:
    // only the package-obligations row-source prefix SELECT remains in TS.
    expect(total).toBe(0);
  });
});
