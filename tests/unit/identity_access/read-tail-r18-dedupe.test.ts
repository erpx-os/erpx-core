import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const familySrc = readAbsent('adapters/identity-user-projection-family-r18.ts');
const dirSrc = readAbsent('adapters/people-directory-facts.ts');
const profileSrc = readAbsent('adapters/profile-account.ts');
const sqlSrc = readAbsent('adapters/iam-probe-sql.ts');

// Lane 174 parity rewrite: userAttributeByIdSql is retired (zero production
// call sites; people-directory-facts kept only a dead import). This local
// builder keeps the historical byte oracle, pinned against
// control_read_plan.rs below.
type UserAttributeProjection = 'id,email' | 'id,name' | 'id,name,email';
const userAttributeByIdSql = (columns: UserAttributeProjection) =>
  `SELECT ${columns} FROM "user" WHERE id=?`;

describe('Identity access read-tail r18 single-id user attribute family', () => {
  test('renders byte-identical SQL to every pre-dedupe wrapper literal', () => {
    expect(userAttributeByIdSql('id,email')).toBe('SELECT id,email FROM "user" WHERE id=?');
    expect(userAttributeByIdSql('id,name')).toBe('SELECT id,name FROM "user" WHERE id=?');
    expect(userAttributeByIdSql('id,name,email')).toBe('SELECT id,name,email FROM "user" WHERE id=?');
    // The same statements live byte-identically in the native registry.
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain('pub const SQL_DIRECTORY_USER_EMAIL');
    expect(port).toContain('SELECT id,email FROM "user" WHERE id=?');
    expect(port).toContain('pub const SQL_PROFILE_ACCOUNT_USER');
    expect(port).toContain('SELECT id,name FROM "user" WHERE id=?');
    expect(port).toContain('pub const SQL_DIRECTORY_USER_ID_NAME_EMAIL');
    expect(port).toContain('SELECT id,name,email FROM "user" WHERE id=?');
    expect(port).toContain('PC_DIRECTORY_USER_EMAIL');
    expect(port).toContain('PC_DIRECTORY_USER_ID_NAME_EMAIL');
    expect(port).toContain('PC_PROFILE_ACCOUNT_USER');
  });

  test('helper retired; former callers plan native kinds with no inline literal left behind', () => {
    expect((familySrc.match(/export const userAttributeByIdSql =/g) ?? []).length).toBe(0);
    expect((dirSrc.match(/\buserAttributeByIdSql\(/g) ?? []).length).toBe(0);
    expect((profileSrc.match(/\buserAttributeByIdSql\(/g) ?? []).length).toBe(0);
    expect(dirSrc).toContain('pc_directory_user_email');
    expect(dirSrc).toContain('pc_directory_user_id_name_email');
    expect(profileSrc).toContain('pc_profile_account_user');
    for (const inline of [
      'SELECT id,email FROM "user" WHERE id=?',
      'SELECT id,name FROM "user" WHERE id=?',
      'SELECT id,name,email FROM "user" WHERE id=?',
    ]) {
      expect(dirSrc).not.toContain(inline);
      expect(profileSrc).not.toContain(inline);
    }
  });

  test('introduces no write or lock and leaves locks and r13-r17 helpers untouched', () => {
    expect(familySrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // The duplicate FOR UPDATE / FOR SHARE lock families stay inline; no lock changed.
    expect(readAbsent('adapters/account_profile_http.rs')).toContain('FOR UPDATE');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('FOR UPDATE');
    for (const h of [
      'roleAllowsSql', 'samePersonSql', 'samePersonQuerySql', 'assignmentActiveQuerySql',
      'memberForShareSql', 'protectedMigrationIdentitySql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'idNameEmailByUserIdsSql', 'publishedRoleSql',
      'grantProbeSql',
    ]) expect((sqlSrc.match(new RegExp(`export const ${h} =`, 'g')) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    const recordSrc18 = readAbsent('adapters/record-source-authority.ts');
    expect(recordSrc18).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((recordSrc18.match(/\brevokedSessionProbeSql\b/g) ?? []).length).toBe(0);
    const port18 = readAbsent('adapters/control_read_plan.rs');
    expect(port18).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port18).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(port18).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id="');
    expect(port18).toContain('28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914');
  });
});

describe('Identity access read-tail r18 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r18 BEFORE=532 baseline', () => {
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
    expect(total).toBeLessThan(532);
  });
});
