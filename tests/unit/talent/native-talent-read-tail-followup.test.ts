import {createHash} from 'node:crypto';
import {existsSync, readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {describe, expect, test} from 'vitest';

const adapters = resolve(__dirname, '../../../modules/talent/server/src/adapters');
const src = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const recordsAdapters = resolve(__dirname, '../../../modules/records/server/src/adapters');
const srcRecords = (name: string) => readFileSync(resolve(recordsAdapters, name), 'utf8');
const platformComposition = resolve(__dirname, '../../../platform/composition/src');
const registry = src('native_talent_read_sql.rs');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');

const READS = [
  {
    constant: 'RD_WORKSPACE_RECORD_READ',
    kind: 'talent_rd_workspace_record_read',
    binds: 10,
    length: 5511,
    digest: 'c9709eeef41c9d4e59fb743579312838a89769c280975b5dd5de46ad6e5e7b02',
    fragments: ["SELECT 1 FROM workspace_records WHERE module_id='talent' AND id=? AND EXISTS(", 'talent_source.id=workspace_records.id', "purchase.package_id='recruit'"],
  },
  {
    constant: 'RD_WORKSPACE_RECORD_READ_UNPERMITTED',
    kind: 'talent_rd_workspace_record_read_unpermitted',
    binds: 10,
    length: 5512,
    digest: 'dd3ea2e5772977e6c104491594a386d02746c7d229e46598479df6392c1a7250',
    fragments: ['AND FALSE AND (talent_source.kind=\'candidate\'', 'talent_source.id=workspace_records.id'],
  },
  {
    constant: 'RD_WORKFORCE_ACTOR_SCOPE_BASE',
    kind: 'talent_rd_workforce_actor_scope_base',
    binds: 19,
    length: 1154,
    digest: '16f054a1c0db37ea50c4c715ba46a251787b26e2117013213363c2b56bb3fedb',
    fragments: ["SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(", 'iam_revoked_sessions'],
  },
  {
    constant: 'RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY',
    kind: 'talent_rd_workforce_actor_scope_authority',
    binds: 25,
    length: 1400,
    digest: '044ee8ff82d257d4f002404f5109ea827d842747a4b5b41dcee1d14423097291',
    fragments: ['EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=?', 'iam_revoked_sessions'],
  },
  {
    constant: 'RD_WORKFORCE_ACTOR_SCOPE_HR',
    kind: 'talent_rd_workforce_actor_scope_hr',
    binds: 23,
    length: 2233,
    digest: '0c383ccf8c99b7d313f8d825d52b1e3eadf52122ead5f488a7cabd366a03dfb8',
    fragments: ['authority_seats) s JOIN (SELECT "id", "user_id", "company_id"', 'iam_same_person(p.user_id,?,s.company_id)'],
  },
  {
    constant: 'RD_WORKFORCE_ACTOR_SCOPE_AUTHORITY_HR',
    kind: 'talent_rd_workforce_actor_scope_authority_hr',
    binds: 29,
    length: 2479,
    digest: '5eb5a14399822e0f2639ff17ed809b9265852538abc01d3dd9dc2dc0ec478149',
    fragments: ['EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=?', 'authority_seats) s JOIN'],
  },
] as const;

function rawSql(constant: string): string {
  const match = registry.match(new RegExp(`const SQL_${constant}: &str =\\n    r#"([\\s\\S]*?)"#;`));
  if (!match) throw new Error(`no raw SQL for ${constant}`);
  return match[1];
}

describe('Talent read-tail follow-up native guard variants', () => {
  test('registers the closed workspace-record and actor-scope variants exactly once', () => {
    for (const read of READS) {
      expect(registry).toContain(`pub const ${read.constant}: &str = "${read.kind}"`);
      expect(registry).toContain(`kind: ${read.constant},`);
      expect(registry).toContain(`sql: SQL_${read.constant},`);
      expect(registry).toContain(`bind_count: ${read.binds},`);
      expect(registry.match(new RegExp(`"${read.kind}"`, 'g')) ?? []).toHaveLength(1);
      const sql = rawSql(read.constant);
      expect(sql.startsWith('SELECT ')).toBe(true);
      expect(sql.match(/\?/g) ?? []).toHaveLength(read.binds);
      expect(sql.length).toBe(read.length);
      expect(sha(sql)).toBe(read.digest);
      for (const fragment of read.fragments) expect(sql, read.kind).toContain(fragment);
      expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    }
  });

  test('routes the workspace-record guard and the current actor scope through native kinds', () => {
    // Shim deletion (W331 section 1, r22/r31/r41 precedent):
    // adapters/records.ts is gone; the talent point read is Rust-owned
    // by the records_rd_talent_workspace_record_* kinds in
    // talent_record_scope.rs, consumed by the composition gate.
    expect(existsSync(resolve(recordsAdapters, 'records.ts'))).toBe(false);
    const records = srcRecords('talent_record_scope.rs');
    expect(records).not.toMatch(/database\.prepare/);
    expect(records).not.toContain('talentExistsSelect');
    expect(records).toContain('RD_TALENT_WORKSPACE_RECORD_READ');
    expect(records).toContain('"records_rd_talent_workspace_record_read"');
    expect(records).toContain('RD_TALENT_WORKSPACE_RECORD_READ => true,');
    expect(records).toContain('RD_TALENT_WORKSPACE_RECORD_READ_UNPERMITTED => false,');
    expect(records).toContain('RD_TALENT_WORKSPACE_RECORD_SOURCE');
    expect(records).toContain('"records_rd_talent_workspace_record_source"');
    expect(records).toContain('pub fn talent_workspace_record_read_sql(');
    expect(records).toContain('pub fn talent_workspace_record_source_sql()');
    expect(records).toContain('TALENT_WORKSPACE_RECORD_SOURCE_BIND_COUNT: usize = 1');
    expect(records).toContain('TALENT_WORKSPACE_RECORD_READ_BIND_COUNT: usize = 10');
    expect(records).toContain('[id, company, branch, department, assignment, user, role, assignment,');
    const composition = readFileSync(resolve(platformComposition, 'records.rs'), 'utf8');
    expect(composition).toContain('async fn talent_point_gate(');
    expect(composition).toContain('let probe_sql = renumber(&talent_workspace_record_source_sql());');
    expect(composition).toContain('let read_sql = renumber(&talent_workspace_record_read_sql(&scope_actor, permitted));');
    expect(composition).toContain('.bind(actor.company_id.as_str())');
    expect(composition).toContain('.bind(actor.branch_id.as_deref())');
    expect(composition).toContain('.bind(actor.department_id.as_deref())');

    const attachment = src('attachment-read.ts');
    expect(attachment).not.toMatch(/database\.prepare/);
    expect(attachment).not.toContain('currentScope.where');
    expect(attachment).toContain('nativeTalentActorScopeExists(database,actor)');

    const scope = src('native-talent-scope.ts');
    for (const [binds, kind] of [
      [16, 'talent_rd_workforce_actor_scope_base'],
      [22, 'talent_rd_workforce_actor_scope_authority'],
      [20, 'talent_rd_workforce_actor_scope_hr'],
      [26, 'talent_rd_workforce_actor_scope_authority_hr'],
    ] as const) {
      expect(scope).toContain(`[${binds},'${kind}']`);
    }
    expect(scope).toContain("[actor.companyId,actor.branchId,actor.departmentId,...scope.args]");
  });

  test('retires the synchronous accepted-hire lease descriptor; async lock plan stays native', () => {
    const purchases = src('purchases.ts');
    // The async owner paths plan the native lock. The synchronous People
    // Payroll pay-group lease descriptor had zero prod consumers and was
    // retired (R8W165); the literal LOCK TABLE statement remains pinned as
    // the registered `talent_rd_owner_source_locks` plan (binds 0).
    expect(purchases).toContain('"talent_rd_owner_source_locks"');
    expect(purchases).not.toContain('database.prepare("LOCK TABLE talent_requisitions,talent_candidates,talent_applications,talent_proposals,talent_offers,talent_hire_handoffs,talent_hire_consumption_receipts IN SHARE ROW EXCLUSIVE MODE")');
    expect(purchases).not.toContain('nativeTalentStatement(database,"talent_rd_owner_source_locks",[])');
    expect(purchases).not.toMatch(/hireHandoffPayGroupSource/);
    expect(purchases).not.toMatch(/export async function hireHandoffPayGroupSourceLocks/);
    expect(registry).toContain('pub const RD_OWNER_SOURCE_LOCKS: &str = "talent_rd_owner_source_locks"');
    expect(registry).toContain('"LOCK TABLE talent_requisitions,talent_candidates,talent_applications,talent_proposals,talent_offers,talent_hire_handoffs,talent_hire_consumption_receipts IN SHARE ROW EXCLUSIVE MODE"');
  });
});
