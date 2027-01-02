import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const sha = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (sql: string) => {
  expect(sql).toContain('SELECT ');
  expect(sql).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
};

const samePersonColumnSql = (a: string, b: string, c: string): string => `SELECT iam_same_person(${a},${b},${c}) same`;
const samePersonQuerySql = samePersonColumnSql("$1", "$2", "$3");
const sessionByUserSql = (tail: string): string => `SELECT id,"createdAt","expiresAt","userAgent" FROM session WHERE "userId"=?${tail}`;
const sessionExistsSql = (tail: string): string => `SELECT 1 FROM session WHERE id=? AND "userId"=?${tail}`;

const sqlSrc = readAbsent('adapters/iam-probe-sql.ts');
const apiSrc = readAbsent('adapters/iam-api.ts');
const readsSrc = read('adapters/iam-service-reads.ts');
const peopleSrc = read('adapters/people-evaluation-facts.ts');
const pushSrc = read('adapters/collaboration-push-session.ts');

const oracle = {
  samePg: { sql: 'SELECT iam_same_person($1,$2,$3) same', sha: '7a43586e956bd2c8945dd0d328ee77058c104ad7b905e4e5ba1f2f65ed81e822' },
  sameQmark: { sql: 'SELECT iam_same_person(?,?,?) same', sha: '89d25802d187f38145e4d5f333b8c38a937a9f8db32e3236028dcb52bfb2361e' },
  sessionsApi: { sql: 'SELECT id,"createdAt","expiresAt","userAgent" FROM session WHERE "userId"=?', sha: 'a1fe46c2ead75638bd0d8b983805432e13a58a7e605b662a49983c38887f386a' },
  sessionsService: { sql: 'SELECT id,"createdAt","expiresAt","userAgent" FROM session WHERE "userId"=? ORDER BY "createdAt" DESC', sha: '669a658f3503d8a1eccef8063ba01d0686f4c37db35f06605683f71a430e26d1' },
  existsApi: { sql: 'SELECT 1 FROM session WHERE id=? AND "userId"=?', sha: '2da4a779305de0f3cdf1c478b0b18b5eced4fcd0631c43868c4709a6b899a6da' },
  existsPush: { sql: 'SELECT 1 FROM session WHERE id=? AND "userId"=? AND "expiresAt">?', sha: '5606aeeb75f5e13b46a4a9d79dfb143d63bee0fd1a5547b4bede0814b4d27637' },
} as const;

describe('Identity access read-tail r20 shared read helpers', () => {
  test('render byte-identically to every pre-dedupe caller literal and stay read-only', () => {
    const members: Array<[string, string, (typeof oracle)[keyof typeof oracle]]> = [
      ['same pg (r19 export)', samePersonQuerySql, oracle.samePg],
      ['same pg', samePersonColumnSql('$1', '$2', '$3'), oracle.samePg],
      ['same qmark', samePersonColumnSql('?', '?', '?'), oracle.sameQmark],
      ['sessions api', sessionByUserSql(''), oracle.sessionsApi],
      ['sessions service', sessionByUserSql(' ORDER BY "createdAt" DESC'), oracle.sessionsService],
      ['exists api', sessionExistsSql(''), oracle.existsApi],
      ['exists push', sessionExistsSql(' AND "expiresAt">?'), oracle.existsPush],
    ];
    for (const [name, actual, member] of members) {
      expect(actual, name).toBe(member.sql);
      expect(sha(actual), name).toBe(member.sha);
      readOnly(actual);
    }
  });

  test('are retired with no owner declaration and no inline literal left behind', () => {
    for (const helper of ['samePersonColumnSql', 'samePersonQuerySql', 'sessionByUserSql', 'sessionExistsSql']) {
      expect((sqlSrc.match(new RegExp(`export const ${helper} =`, 'g')) ?? []).length, helper).toBe(0);
    }
    expect((sqlSrc.match(/\bsamePersonColumnSql\(/g) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-api.ts'))).toBe(false);
    expect((apiSrc.match(/\bsessionByUserSql\(/g) ?? []).length).toBe(0);
    expect((apiSrc.match(/\bsessionExistsSql\(/g) ?? []).length).toBe(0);
    expect((readsSrc.match(/\bsessionByUserSql\(/g) ?? []).length).toBe(0);
    expect(readsSrc).toContain('nativeSessionList');
    expect((peopleSrc.match(/\bsamePersonColumnSql\(/g) ?? []).length).toBe(0);
    expect((pushSrc.match(/\bsessionExistsSql\(/g) ?? []).length).toBe(0);
    expect(pushSrc).toContain('pc_push_session_exists');
    for (const literal of [oracle.samePg.sql, oracle.sameQmark.sql]) {
      expect(peopleSrc).not.toContain(literal);
    }
    expect(apiSrc).not.toContain(oracle.sessionsApi.sql);
    expect(readsSrc).not.toContain(oracle.sessionsService.sql);
    expect(apiSrc).not.toContain(oracle.existsApi.sql);
    expect(pushSrc).not.toContain(oracle.existsPush.sql);
    expect(sqlSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain(oracle.samePg.sql);
    expect(port).toContain(oracle.sameQmark.sql);
    expect(port).toContain(oracle.existsApi.sql);
    expect(port).toContain(oracle.existsPush.sql);
    const lane45 = read('adapters/native_lane_45/postgres.rs');
    expect(lane45).toContain('TS_ORACLE_SQL');
    expect(lane45).toContain('WHERE \\"userId\\"=? ORDER BY \\"createdAt\\" DESC');
    expect(lane45).toContain('SQL_SESSION_LIST');
  });

  test('leaves locks and control-plane reads untouched; r2-r19 helpers retired', () => {
    for (const h of [
      'roleAllowsSql', 'samePersonSql', 'samePersonQuerySql', 'assignmentActiveQuerySql',
      'memberForShareSql', 'protectedMigrationIdentitySql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'idNameEmailByUserIdsSql', 'publishedRoleSql',
      'grantProbeSql',
    ]) expect((sqlSrc.match(new RegExp(`export const ${h} =`, 'g')) ?? []).length, h).toBe(0);
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    const plan = read('adapters/control_read_plan.rs');
    expect(plan).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe"');
    expect(plan).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =');
    expect(plan.match(/pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/)?.[1]?.replace(/\\"/g, '"')).toBe('SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?');
    expect(plan.match(/pub const SQL_REVOKED_SESSION_QUERY: &str =\s*\n\s*"((?:[^"\\]|\\.)*)";/)?.[1]?.replace(/\\"/g, '"')).toBe('SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND company_id=$2 AND user_id=$3');
    const authority = read('adapters/record-source-authority.ts');
    expect(authority).toContain("NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((authority.match(/\brevokedSessionProbeSql\b/g) ?? []).length).toBe(0);
    expect(read('adapters/account_profile_http.rs')).toContain('FOR UPDATE');
    expect(read('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(read('adapters/product-sso-store.ts')).not.toContain('FOR UPDATE');
    expect(read('adapters/account_sso_postgres.rs')).toContain('FOR UPDATE');
    expect(read('adapters/iam-transactions.ts')).toContain('pc_transaction_assignment_company');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-migrations.ts'))).toBe(false);
    expect(read('adapters/work-ui-layout-authority.ts')).toContain('pc_session_local_share');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-api.ts'))).toBe(false);
    expect(read('adapters/control_read_plan.rs')).toContain('pub const PC_SESSION_IDS_BY_USER: &str = "pc_session_ids_by_user"');
    expect(read('adapters/native-control-read-plan.ts')).toContain("['pc_session_ids_by_user']");
    expect(read('adapters/control_read_plan.rs')).toContain('FROM active_work_contexts c JOIN assignments a');
  });
});

describe('Identity access read-tail r20 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r20 BEFORE=528 baseline (r21 lowered 525 to 522)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) {
          total += (readFileSync(p, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
        }
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(528);
    expect(total).toBeLessThanOrEqual(522);
  });
});
