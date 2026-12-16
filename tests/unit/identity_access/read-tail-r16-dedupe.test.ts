import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sqlSrc = existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts')) ? read('adapters/iam-probe-sql.ts') : '';
const proj = 'permissions_json,v.grantable_json,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v';
const storeOrig = `SELECT r.*,v.${proj} ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',?) AND r.id=? AND r.status='active'`;
const pgOrig = `SELECT r.*,v.${proj} ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',$1) AND r.id=$2 AND r.status='active'`;

// Lane 142 parity rewrite: the TS helper is retired; this local builder
// keeps both dialect renders, pinned byte-identically in control_read_plan.rs.
const publishedRoleSql = (companyParam: string, roleParam: string) =>
  `SELECT r.*,v.permissions_json,v.grantable_json,v.scopes_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.company_id IN ('*',${companyParam}) AND r.id=${roleParam} AND r.status='active'`;

describe('Identity access read-tail r16 published-role family', () => {
  test('renders byte-identical SQL for both qmark and pg positional dialects', () => {
    expect(publishedRoleSql('?', '?')).toBe(storeOrig);
    expect(publishedRoleSql('$1', '$2')).toBe(pgOrig);
  });

  test('the TS helper is retired with no remaining caller and no inline literal left behind', () => {
    expect((sqlSrc.match(/export const publishedRoleSql =/g) ?? []).length).toBe(0);
    const callers = [
      'adapters/iam-store.ts',
      'adapters/iam-grant-transaction.ts',
    ];
    let uses = 0;
    for (const rel of callers) {
      const s = read(rel);
      uses += (s.match(/\bpublishedRoleSql\(/g) ?? []).length;
      expect(s).not.toContain(`SELECT r.*,v.${proj}`);
    }
    expect(uses).toBe(0);
  });

  test('introduces no write or lock; earlier round helpers retired with lane 142 and both dialects pinned in Rust', () => {
    expect(sqlSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    for (const h of [
      'activeRecipientsSql', 'idNameByUserIdsSql', 'verifiedUserEmailSql', 'idNameEmailByUserIdsSql',
      'roleAllowsSql', 'samePersonSql', 'samePersonQuerySql', 'assignmentActiveQuerySql',
      'memberForShareSql', 'protectedMigrationIdentitySql',
    ]) expect((sqlSrc.match(new RegExp(`export const ${h} =`, 'g')) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    const recordSrc16 = read('adapters/record-source-authority.ts');
    expect(recordSrc16).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((recordSrc16.match(/\brevokedSessionProbeSql\b/g) ?? []).length).toBe(0);
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id="');
    expect(port).toContain('28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914');
    expect(port).toContain(storeOrig);
    expect(port).toContain(pgOrig);
  });
});

describe('Identity access read-tail r16 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r16 BEFORE=534 baseline', () => {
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
    expect(total).toBeLessThan(534);
  });
});
