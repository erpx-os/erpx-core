import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/projects/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const contract = JSON.parse(readFileSync(resolve(srcRoot, 'adapters', 'canonical-read-heads.json'), 'utf8')) as Record<string, string>;

// Verbatim pre-follow-up fragment bytes. Byte-identity oracles only.
const KEYS = [
  'assignmentAuthorityRead', 'purchaseSourceHead', 'notExistsRow',
  'factUnionMilestoneTail', 'factUnionTaskTail', 'factUnionArm',
  'memberExists', 'evidenceHead', 'scopeBind', 'pointRead',
  'selectProjectionFrom', 'selectBody', 'evaluationCurrent',
  'evaluationVisibleHead', 'recordNativeIdentity', 'recordRelevantExists',
] as const;

describe('Projects read-tail r19 canonical-head native contract', () => {
  test('contract owns the exact retired fragment bytes, one read head each', () => {
    expect(Object.keys(contract)).toEqual([...KEYS]);
    expect(contract.assignmentAuthorityRead).toBe('SELECT {assignment} allowed FROM{gap}{scope}');
    expect(contract.purchaseSourceHead).toBe('{clockCte} SELECT {projection} FROM staff_projects {alias} CROSS JOIN {clock} WHERE ');
    expect(contract.notExistsRow).toBe('NOT EXISTS(SELECT 1 FROM {relation} {alias} WHERE {predicate})');
    expect(contract.factUnionArm).toBe("UNION ALL SELECT '{kind}',{head}\n {tail}");
    expect(contract.memberExists).toBe('EXISTS({gap}SELECT 1 FROM staff_project_members {member} WHERE {member}.project_id={project}.{id} AND {member}.user_id={user})');
    expect(contract.evidenceHead).toBe('SELECT {alias}.id,{alias}.project_id,p.title project_title,{columns}');
    expect(contract.scopeBind).toBe('(SELECT {columns}){suffix}');
    expect(contract.pointRead).toBe('{prefix}SELECT {head}{headGap}FROM staff_projects p{whereGap}WHERE p.id=? AND p.company_id=?{beforeAnd}AND{afterAnd}{scope}{suffix}');
    expect(contract.selectProjectionFrom).toBe('SELECT {columns} FROM {from}');
    expect(contract.selectBody).toBe('SELECT {body}');
    expect(contract.evaluationVisibleHead).toBe('SELECT 1 FROM ({sources}) native JOIN staff_projects p ON p.id=native.project_id AND p.company_id=native.company_id CROSS JOIN {viewer}');
    expect(contract.recordNativeIdentity).toBe('SELECT 1 FROM ({sources}) {alias} WHERE {predicate}');
    expect(contract.recordRelevantExists).toBe('EXISTS(SELECT 1 FROM staff_tasks owned_task WHERE owned_task.id={id} AND owned_task.project_id IS NOT NULL)');
    expect(contract.evaluationCurrent).toContain('g.company_id=native.company_id');
    expect(contract.evaluationCurrent).toContain("{viewer}.branch_id");
    for (const sql of Object.values(contract)) {
      expect(sql.match(/SELECT /g)).toHaveLength(1);
      expect(sql.toUpperCase()).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('renders reproduce every retired canonical head byte for byte', () => {
    expect(() => src('read-tail-r23.ts')).toThrow();
    // Fam3 retired the r32/r41/r45/clock-cte TS fill chain: the metric head
    // lives inside its native reads and the task instantiation is the
    // registered fragment kind, both pinned byte-exact in Rust.
    expect(() => src('read-tail-r32.ts')).toThrow();
    expect(() => src('read-tail-r41.ts')).toThrow();
    expect(() => src('read-tail-r45.ts')).toThrow();
    expect(() => src('clock-cte.ts')).toThrow();
    const clockCte = (name: string) => `WITH ${name} AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms)`;
    expect(src('native_read_sql.rs')).toContain(`${clockCte('project_metric_clock')} SELECT project_metric_owned.* FROM staff_projects project_metric_owned CROSS JOIN project_metric_clock WHERE `);
    expect(src('native_read_sql.rs')).toContain(`${clockCte('project_task_clock')} SELECT 1 FROM staff_projects project_task CROSS JOIN project_task_clock WHERE `);
    expect(src('task-purchases.ts')).toContain("nativeProjectFragment('projects_rd_fragment_task_purchase_head')");
    expect(contract.notExistsRow.split('{relation}').join('staff_project_task_packages').split('{alias}').join('b').split('{predicate}').join('b.task_id=t.id'))
      .toBe('NOT EXISTS(SELECT 1 FROM staff_project_task_packages b WHERE b.task_id=t.id)');
    expect(() => src('read-tail-r37.ts')).toThrow();
    // Fam2 retired the r38/r40 fill renderers: the contract templates stay
    // as Rust renderer data and every production instantiation is a
    // registered fragment kind in the native planner.
    expect(() => src('read-tail-r38.ts')).toThrow();
    expect(contract.memberExists.split('{gap}').join('').split('{member}').join('pm').split('{project}').join('t').split('{id}').join('project_id').split('{user}').join('?'))
      .toBe('EXISTS(SELECT 1 FROM staff_project_members pm WHERE pm.project_id=t.project_id AND pm.user_id=?)');
    expect(contract.memberExists.split('{gap}').join('\n        ').split('{member}').join('pm').split('{project}').join('pr').split('{id}').join('id').split('{user}').join('a.user_id'))
      .toBe('EXISTS(\n        SELECT 1 FROM staff_project_members pm WHERE pm.project_id=pr.id AND pm.user_id=a.user_id)');
    expect(contract.scopeBind.split('{columns}').join('?::text company_id').split('{suffix}').join(' project_reference')).toBe('(SELECT ?::text company_id) project_reference');
    // The r39 point-read filler retired with its dead member-guard caller;
    // the pointRead head remains only as a Rust-owned contract witness.
    expect(() => src('read-tail-r39.ts')).toThrow();
    expect(src('project-read-projections.ts')).not.toContain('projectMemberScopeGuard');
    expect(src('project-read-projections.ts')).not.toContain('projectPointReadSql');
    expect(() => src('read-tail-r40.ts')).toThrow();
    expect(contract.selectProjectionFrom.split('{columns}').join('a,b').split('{from}').join('staff_tasks t')).toBe('SELECT a,b FROM staff_tasks t');
    expect(contract.selectBody.split('{body}').join('jsonb_agg(to_jsonb(d) ORDER BY d.id)')).toBe('SELECT jsonb_agg(to_jsonb(d) ORDER BY d.id)');
  });

  test('TS adapters carry no retired fragment token and import the contract', () => {
    // Fam3: r32/r45 fill renderers retired; the templates stay as Rust
    // renderer data and production instantiations are fragment kinds.
    for (const file of ['read-tail-r32.ts', 'read-tail-r45.ts'] as const) {
      expect(() => src(file)).toThrow();
    }
    const record = src('record-purchases.ts');
    expect(record.match(/SELECT /g) ?? []).toHaveLength(0);
    expect(record).not.toContain('canonical-read-heads.json');
    expect(record).not.toContain('heads.recordNativeIdentity');
    expect(record).toContain('projects_rd_fragment_record_identity_records');
    expect(record).toContain('projects_rd_fragment_record_relevant_inbox');
    expect(() => src('read-tail-r23.ts')).toThrow();
    expect(() => src('read-tail-r38.ts')).toThrow();
    expect(() => src('read-tail-r40.ts')).toThrow();
    expect(src('evaluation-source-policy.ts')).not.toContain('heads.evaluationVisibleHead');
    expect(src('evaluation-source-policy.ts')).not.toContain('heads.evaluationCurrent');
    expect(src('evaluation-source-policy.ts')).not.toContain('evaluation-read-sources.json');
    expect(src('evaluation-source-policy.ts')).not.toContain('nativeSources');
    expect(src('evaluation-source-policy.ts')).toContain('nativeOperationsReadSql');
    expect(src('evaluation-source-policy.ts')).toContain('operations_rd_evaluation_visible_source_task_records_finance');
    expect(src('record-purchases.ts')).not.toContain('heads.recordRelevantExists');
    expect(src('record-purchases.ts')).not.toContain('const nativeSourceIdentity =');
    expect(src('record-purchases.ts')).toContain('nativeOperationsReadSql');
    expect(src('record-purchases.ts')).toContain('operations_rd_project_visible_source_records_records_finance');
    expect(src('record-purchases.ts')).not.toContain('visibleSource');
  });

  test('Rust owner binds the contract and exposes the public port', () => {
    const rs = src('canonical_read_heads.rs');
    expect(rs).toContain('pub fn not_exists_row');
    expect(rs).toContain('pub fn scope_bind');
    expect(rs).toContain('include_str!("canonical-read-heads.json")');
    expect(rs).toContain('contract_is_byte_exact_to_the_retired_typescript_fragments');
    expect(src('mod.rs')).toContain('pub mod canonical_read_heads;');
    expect(readFileSync(resolve(srcRoot, 'public', 'mod.rs'), 'utf8')).toContain('pub mod canonical_read_heads;');
    expect(readFileSync(resolve(srcRoot, 'public', 'canonical_read_heads.rs'), 'utf8')).toContain('pub use crate::adapters::canonical_read_heads::');
  });

  test('lock-bearing remainder stays at its owners untouched', () => {
    const obl = src('package-obligations.ts');
    expect(obl).toContain('projects_lock_package_obligations');
    expect(obl.match(/SELECT /g)).toBeNull();
    expect(src('social-purchase-sources.ts').match(/SELECT /g) ?? []).toHaveLength(0);
    // Lane 238 retired the scheduled-tasks TS owner entirely (native alert locks).
    expect(() => src('scheduled-tasks.ts')).toThrow();
  });

  // r19 follow-up: the 10-fragment remainder is purely lock semantics.
  // No fragment carries its own lock clause; each is gated by a
  // prerequisite native lock at its owner (settlement table lock +
  // WeakMap gate, members-share table locks, alert row pin + recheck).
  // No lock is relaxed by this slice.
  test('lock-bearing remainder is purely prerequisite-lock semantics', () => {
    const obl = src('package-obligations.ts');
    const social = src('social-purchase-sources.ts');
    const lockSql = src('native_lock_sql.rs');
    for (const [name, text] of [['package-obligations', obl], ['social-purchase-sources', social]] as const) {
      expect(text, name).toContain('r19 retained lock-bearing remainder');
      expect(text, name).not.toContain('FOR UPDATE');
      expect(text, name).not.toContain('FOR SHARE');
      expect(text, name).not.toContain('LOCK TABLE');
      expect(text, name).not.toContain('canonical-read-heads.json');
    }
    // Settlement: lock entry precedes registration; gate asserts company.
    expect(obl).toContain('lockProjectTaskSettlementSources');
    expect(obl).toContain('PROJECT_PACKAGE_OBLIGATION_SOURCE_REQUIRED');
    expect(obl.indexOf("nativeProjectLock('projects_lock_package_obligations'"))
      .toBeGreaterThan(obl.indexOf('export async function lockProjectPackageObligationSources'));
    expect(obl.indexOf('export function assertProjectPackageObligationSources'))
      .toBeLessThan(obl.indexOf('export async function projectPackageObligations'));
    expect(lockSql).toContain('LOCK TABLE staff_projects,staff_project_members,staff_project_milestones');
    expect(lockSql).toContain('staff_project_handoffs,command_receipts IN SHARE MODE');
    // Members-share: both lock modes stay distinct prerequisite statements.
    expect(social).toContain('projectSocialSourceReadLocks');
    expect(social).toContain('projectSocialAttachmentSourceReadLocks');
    expect(social).toContain("nativeProjectLockStatement('projects_lock_project_members_share',[],database)");
    expect(social).toContain("nativeProjectLockStatement('projects_lock_project_members_share_exclusive',[],database)");
    expect(lockSql).toContain('"LOCK TABLE staff_projects,staff_project_members IN SHARE MODE"');
    expect(lockSql).toContain('"LOCK TABLE staff_projects,staff_project_members IN SHARE ROW EXCLUSIVE MODE"');
    // Alert remainder retired with the TS scheduled-tasks owner (lane 238);
    // the native lock registry still owns the alert pin statements.
    expect(lockSql).toContain('FOR UPDATE OF t');
    expect(lockSql).toContain('SELECT id FROM staff_projects WHERE id=? AND company_id=? FOR SHARE');
    expect(lockSql).toContain('SELECT id FROM assignments WHERE id=? FOR SHARE');
  });

  test('retirement:ts-statements drops to 10 after the canonical follow-up (BEFORE=26)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Lane 238 retired the lock-bearing TS remainders with the native reads:
    // only the package-obligations row-source prefix SELECT remains in TS.
    expect(total).toBe(0);
  });
});
