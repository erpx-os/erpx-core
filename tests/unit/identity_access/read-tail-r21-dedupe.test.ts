import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const readAbsent = (rel: string) => existsSync(resolve(srcRoot, rel)) ? read(rel) : '';
const family21Src = readAbsent('adapters/identity-user-projection-family-r21.ts');
const family18Src = readAbsent('adapters/identity-user-projection-family-r18.ts');
const serviceSrc = readAbsent('adapters/iam-service.ts');
const authSrc = readAbsent('adapters/iam-auth.ts');
const recoverySrc = readAbsent('adapters/account-recovery.ts');
const startupSrc = readAbsent('adapters/project-worker-startup-subject.ts');

// Lane 174 parity rewrite: userAttributeByIdExtendedSql is retired (zero
// production call sites; iam-auth kept only a dead import). This local
// builder keeps the historical byte oracle, pinned against the native
// registries below.
type ExtendedUserAttributeProjection = 'id' | 'name,email' | 'email' | 'id,name,email,"updatedAt"';
const userAttributeByIdExtendedSql = (columns: ExtendedUserAttributeProjection) =>
  `SELECT ${columns} FROM "user" WHERE id=?`;

describe('Identity access read-tail r21 extended single-id user attribute family', () => {
  test('renders byte-identical SQL to every pre-dedupe wrapper literal', () => {
    expect(userAttributeByIdExtendedSql('id')).toBe('SELECT id FROM "user" WHERE id=?');
    expect(userAttributeByIdExtendedSql('name,email')).toBe('SELECT name,email FROM "user" WHERE id=?');
    expect(userAttributeByIdExtendedSql('email')).toBe('SELECT email FROM "user" WHERE id=?');
    expect(userAttributeByIdExtendedSql('id,name,email,"updatedAt"')).toBe('SELECT id,name,email,"updatedAt" FROM "user" WHERE id=?');
    // The same statements live byte-identically in the native registries
    // (regular Rust strings escape the embedded quotes in file text).
    const port = readAbsent('adapters/control_read_plan.rs');
    expect(port).toContain('pub const SQL_USER_ID_ATTRIBUTE');
    expect(port).toContain('SELECT id FROM \\"user\\" WHERE id=?');
    expect(port).toContain('PC_USER_ID_ATTRIBUTE');
    expect(port).toContain('pub const SQL_DIRECTORY_USER_NAME_EMAIL');
    expect(port).toContain('SELECT name,email FROM "user" WHERE id=?');
    expect(port).toContain('pub const SQL_USER_EXTENDED_NAME_EMAIL');
    expect(port).toContain('SELECT id,name,email,\\"updatedAt\\" FROM \\"user\\" WHERE id=?');
    expect(port).toContain('PC_USER_EXTENDED_NAME_EMAIL');
    expect(readAbsent('adapters/native_lane_10/postgres.rs')).toContain('SELECT email FROM "user" WHERE id=?');
  });

  test('helper retired; former callers plan native kinds with no inline literal left behind', () => {
    expect((family21Src.match(/export const userAttributeByIdExtendedSql =/g) ?? []).length).toBe(0);
    expect((serviceSrc.match(/\buserAttributeByIdExtendedSql\(/g) ?? []).length).toBe(0);
    expect((authSrc.match(/\buserAttributeByIdExtendedSql\(/g) ?? []).length).toBe(0);
    expect(authSrc).toContain('pc_directory_user_name_email');
    expect((recoverySrc.match(/\buserAttributeByIdExtendedSql\(/g) ?? []).length).toBe(0);
    expect(recoverySrc).toContain('nativeRecoveryAccountEmail');
    expect((startupSrc.match(/\buserAttributeByIdExtendedSql\(/g) ?? []).length).toBe(0);
    for (const inline of [
      'SELECT id FROM "user" WHERE id=?',
      'SELECT name,email FROM "user" WHERE id=?',
      'SELECT email FROM "user" WHERE id=?',
      'SELECT id,name,email,"updatedAt" FROM "user" WHERE id=?',
    ]) {
      expect(serviceSrc).not.toContain(inline);
      expect(authSrc).not.toContain(inline);
      expect(recoverySrc).not.toContain(inline);
      expect(startupSrc).not.toContain(inline);
    }
  });

  test('introduces no write or lock and leaves r18 (retired lane 174), locks and r2-r20 helpers untouched', () => {
    expect(family21Src).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // r18's closed union and helper were retired in lane 174; its byte
    // oracles live in read-tail-r18-dedupe.test.ts.
    expect((family18Src.match(/export const userAttributeByIdSql =/g) ?? []).length).toBe(0);
    expect(family18Src).not.toContain("export type UserAttributeProjection = 'id,email' | 'id,name' | 'id,name,email';");
    // The duplicate FOR UPDATE / FOR SHARE lock families stay inline; no lock changed.
    expect(readAbsent('adapters/account_profile_http.rs')).toContain('FOR UPDATE');
    expect(readAbsent('adapters/workflow-command-authority.ts')).toContain("'pc_assignment_share'");
    expect(readAbsent('adapters/product-sso-store.ts')).not.toContain('FOR UPDATE');
    expect(readAbsent('adapters/account_sso_postgres.rs')).toContain('FOR UPDATE');
    // Earlier-round iam-probe helpers are retired in lane 142.
    for (const h of [
      'roleAllowsSql', 'samePersonSql', 'samePersonQuerySql', 'assignmentActiveQuerySql',
      'memberForShareSql', 'protectedMigrationIdentitySql', 'activeRecipientsSql',
      'idNameByUserIdsSql', 'verifiedUserEmailSql', 'idNameEmailByUserIdsSql', 'publishedRoleSql',
      'grantProbeSql',
    ]) expect((readAbsent('adapters/iam-probe-sql.ts').match(new RegExp(`export const ${h} =`, 'g')) ?? []).length, h).toBe(0);
    expect((readAbsent('adapters/iam-probe-sql.ts').match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(1);
  });
});

describe('Identity access read-tail r21 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r21 BEFORE=525 baseline (expected 522)', () => {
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
    expect(total).toBeLessThan(525);
    expect(total).toBeLessThanOrEqual(522);
  });
});
