import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const hash = (rel: string) => createHash('sha256').update(readAbsent(rel)).digest('hex');
const calls = (rel: string, name: string) => (readAbsent(rel).match(new RegExp(`\\b${name}\\b`, 'g')) ?? []).length;

// Pre-dedupe literals captured from HEAD. Rendered helper output must match exactly.
const O_CAL = `SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,?) LIMIT 1`;
const O_COL = `SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND revoked_at IS NULL
      AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?) LIMIT 1`;
const O_PLF = `?::text IS NULL OR EXISTS(SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint))`;
const O_IP = `SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND (login_policy IN ('emergency','directory') OR status!='active')`;
const O_IS = `SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND login_policy='emergency' AND status='active'`;
const TAIL_CAL = `scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,?) LIMIT 1`;
const TAIL_COL = `revoked_at IS NULL
      AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?) LIMIT 1`;
const TAIL_PLF = `scope_kind='holding' AND iam_role_allows(role,company_id,'iam.directory.manage') AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)`;
const TAIL_IP = `(login_policy IN ('emergency','directory') OR status!='active')`;
const TAIL_IS = `login_policy='emergency' AND status='active'`;

// Lane 142 parity rewrite: both TS heads are retired (zero production call
// sites; the pair head fed only the retired protectedMigrationIdentitySql).
// These local builders keep the historical byte oracles, pinned against
// control_read_plan.rs below.
const assignmentCompanyUserProbeSql = (tail: string): string => `SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND ${tail}`;
const iamMembersPairSql = (tail: string): string => `SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND ${tail}`;

describe('Identity access read-tail r32 byte oracles', () => {
  test('company+user assignment probe renders byte-identically at all three tails', () => {
    expect(assignmentCompanyUserProbeSql(TAIL_CAL)).toBe(O_CAL);
    expect(assignmentCompanyUserProbeSql(TAIL_COL)).toBe(O_COL);
    expect(`?::text IS NULL OR EXISTS(${assignmentCompanyUserProbeSql(TAIL_PLF)})`).toBe(O_PLF);
    expect(assignmentCompanyUserProbeSql('')).toBe('SELECT 1 FROM assignments WHERE company_id=? AND user_id=? AND ');
    expect(assignmentCompanyUserProbeSql(TAIL_CAL)).not.toBe(assignmentCompanyUserProbeSql(TAIL_COL));
  });

  test('iam_members pair probe renders byte-identically and keeps $n binds', () => {
    expect(iamMembersPairSql(TAIL_IP)).toBe(O_IP);
    expect(iamMembersPairSql(TAIL_IS)).toBe(O_IS);
    expect(iamMembersPairSql('')).toBe('SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND ');
    expect(iamMembersPairSql(TAIL_IP)).not.toBe(iamMembersPairSql(TAIL_IS));
    expect(iamMembersPairSql(TAIL_IP)).toContain('company_id=$1 AND user_id=$2');
  });
});

describe('Identity access read-tail r32 wiring', () => {
  test('both TS heads are retired; former sites plan native kinds and carry no inline head', () => {
    const helper = readAbsent('adapters/read-tail-family-r32.ts');
    expect((helper.match(/export const assignmentCompanyUserProbeSql =/g) ?? []).length).toBe(0);
    expect((helper.match(/export const iamMembersPairSql =/g) ?? []).length).toBe(0);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);

    expect(calls('adapters/calendar-commands-facts.ts', 'assignmentCompanyUserProbeSql')).toBe(0);
    expect(calls('adapters/collaboration-inbox-sources.ts', 'assignmentCompanyUserProbeSql')).toBe(0);
    expect(calls('adapters/people-lifecycle-facts.ts', 'assignmentCompanyUserProbeSql')).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(calls('adapters/iam-service.ts', 'iamMembersPairSql')).toBe(0);

    const cal = readAbsent('adapters/calendar-commands-facts.ts');
    const col = readAbsent('adapters/collaboration-inbox-sources.ts');
    const plf = readAbsent('adapters/people-lifecycle-facts.ts');
    const is = readAbsent('adapters/iam-service.ts');
    expect(plf).toContain('pc_lifecycle_directory_guard');
    expect(is).toContain('pc_emergency_member_pair');

    expect(cal).not.toContain('db.prepare(`SELECT 1 FROM assignments');
    expect(col).not.toContain('db.prepare(`SELECT 1 FROM assignments WHERE company_id=? AND user_id=?');
    expect(plf).not.toContain('OR EXISTS(SELECT 1 FROM assignments');
    expect(is).not.toContain('"SELECT 1 FROM iam_members WHERE company_id=$1 AND user_id=$2 AND login_policy');
    // The native registry carries every retired head at byte parity.
    const port = readAbsent('adapters/control_read_plan.rs');
    for (const sql of [O_CAL, O_COL, O_PLF, O_IP, O_IS]) expect(port).toContain(sql);
    expect(port).toContain('pub const PC_PROTECTED_MIGRATION_IDENTITY: &str');
    expect(port).toContain('pub const PC_EMERGENCY_MEMBER_PAIR: &str');
    expect(port).toContain('pub const PC_LIFECYCLE_DIRECTORY_GUARD: &str');
  });

  test('locks, advisory, native kinds and r1-r31 helpers stay untouched', () => {
    const helper = readAbsent('adapters/read-tail-family-r32.ts');
    expect(helper).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(readAbsent('adapters/record-source-authority.ts')).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect(readAbsent('adapters/record-source-authority.ts')).not.toContain('revokedSessionProbeSql');
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe";');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    for (const [rel, name] of [
      ['adapters/read-tail-family-r31.ts', 'workforceActorScopeSql'],
      ['adapters/read-tail-family-r29.ts', 'assignmentActiveProbeSql'],
      ['adapters/read-tail-family-r27.ts', 'iamConnectionByIdSql'],
    ] as const) expect((readAbsent(rel).match(new RegExp(`export const ${name} =`, 'g')) ?? []).length, rel).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/read-tail-family-r30.ts'))).toBe(false);
    expect((readAbsent('adapters/read-tail-family-r28.ts').match(/export const assignmentRoleSql =/g) ?? []).length).toBe(0);
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('SELECT * FROM sso_browser_transactions WHERE id=? FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('SELECT * FROM sso_browser_transactions WHERE id=$1 FOR UPDATE');
    expect(readdirSync(srcRoot, { recursive: true }).filter((f) => String(f).endsWith('.rs')).length).toBeGreaterThan(0);
  });
});

describe('Identity access read-tail r32 retirement check', () => {
  test('retirement:ts-statements pins the current owner count of 0', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(372);
    expect(total).toBe(0);
  });
});
