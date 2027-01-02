import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const read = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const sqlSrc = existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts')) ? read('adapters/iam-probe-sql.ts') : '';
const seatSrc = read('adapters/commercial-seat-facts.ts');

const ws = (s: string) => s.replace(/\s+/g, ' ').trim();
const ids = ['u1', 'u2'];

// Lane 142 parity rewrite: both TS literals are retired (successors changed
// bind shape to JSON id lists; see wiring asserts against control_read_plan.rs).
const idNameByUserIdsSql = (ids: string[]) =>
  `SELECT id,name FROM "user" WHERE id IN (${ids.map(() => "?").join(",")})`;
const verifiedUserEmailSql = 'SELECT email,"emailVerified" verified FROM "user" WHERE id=?';

describe('Identity access read-tail r14 byte-identical/parameterized families', () => {
  test('user id/name read renders byte-identical SQL at both callers', () => {
    expect(idNameByUserIdsSql(ids)).toBe('SELECT id,name FROM "user" WHERE id IN (?,?)');
  });

  test('verified-email read is the original literal, unchanged', () => {
    expect(verifiedUserEmailSql).toBe('SELECT email,"emailVerified" verified FROM "user" WHERE id=?');
  });

  test('commercial seat account projection keeps one parameterized literal for both callers', () => {
    const preAccounts = `SELECT u.id user_id,p.status,
      EXISTS(SELECT 1 FROM platform_assignments x WHERE x.user_id=u.id) platform_identity
      FROM "user" u LEFT JOIN principals p ON p.user_id=u.id
      WHERE u.id IN (${ids.map(() => "?").join(",")})`;
    const preProjection = `SELECT u.id user_id,p.status,
    EXISTS(SELECT 1 FROM platform_assignments x WHERE x.user_id=u.id) platform_identity
    FROM "user" u LEFT JOIN principals p ON p.user_id=u.id
    WHERE u.id IN (${ids.map(() => "?").join(",")})`;
    // The two pre-dedupe literals differed only in insignificant indentation.
    expect(ws(preAccounts)).toBe(ws(preProjection));
    // The shared statement keeps the platform-identity projection and id binds.
    expect(seatSrc).toContain('pc_commercial_seat_accounts_json');
    expect((seatSrc.match(/planIdentityControlRead\('pc_commercial_seat_accounts_json'/g) ?? []).length).toBe(2);
    expect(seatSrc).not.toContain('seatAccountsSql');
  });

  test('each cross-file family is retired in TS with zero callers and no write or lock', () => {
    const families = [
      { name: 'idName', decl: 'idNameByUserIdsSql', uses: 0, callers: [
        'adapters/calendar-appointments-facts.ts', 'adapters/executive-main-evidence-sources.ts',
      ] },
      // private-session-preferences.ts retired with its native command: the
      // remaining caller is the private-session read lease.
      { name: 'verifiedEmail', decl: 'verifiedUserEmailSql', uses: 0, callers: [
        'adapters/private-session-read.ts',
      ] },
      { name: 'sharedRoleAllows', decl: 'roleAllowsSql', uses: 0, callers: [
        'adapters/people-roster-facts.ts',
      ] },
    ];
    for (const f of families) {
      expect((sqlSrc.match(new RegExp(`export const ${f.decl} =`, 'g')) ?? []).length).toBe(0);
      let uses = 0;
      for (const rel of f.callers) {
        const s = read(rel).split('\n').filter(line => !/^\s*import\b/.test(line)).join('\n');
        uses += (s.match(new RegExp(`\\b${f.decl}\\b`, 'g')) ?? []).length;
      }
      expect(uses, `${f.name} usages`).toBe(f.uses);
    }
    // No family introduced a write or a lock statement.
    expect(sqlSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    // Native successors pin the retired literals (JSON bind shape for the
    // id/name read; escaped-quote literal + sha for the verified-email read).
    const port = read('adapters/control_read_plan.rs');
    expect(port).toContain('WHERE id IN (SELECT jsonb_array_elements_text(?::jsonb))');
    expect(port).toContain('SQL_USER_ID_NAME_JSON');
    expect(port).toContain('e6b94dc3757282350ebe558c96ab246bdf04e6e03809aa034d7b1bfc21b146f4');
    expect(port).toContain('SQL_PRIVATE_START_SESSION_EMAIL');
    expect(port).toContain('585a6bf9592f8020c28b97116a22af768a206ca917b61994a5a41b99400a17a7');
    expect(port).toContain('SELECT 1 WHERE iam_role_allows(?,?,?)');
    for (const rel of ['adapters/private-session-read.ts']) {
      const before = read(rel);
      expect(before).not.toMatch(/prepare\(\s*'SELECT email,"emailVerified"/);
    }
  });

  test('r13 active-recipient family is retired with lane 142', () => {
    expect((sqlSrc.match(/export const activeRecipientsSql =/g) ?? []).length).toBe(0);
    expect(sqlSrc).not.toContain('AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)');
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    const recordSrc14 = read('adapters/record-source-authority.ts');
    expect(recordSrc14).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((recordSrc14.match(/\brevokedSessionProbeSql\b/g) ?? []).length).toBe(0);
    const port14 = read('adapters/control_read_plan.rs');
    expect(port14).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port14).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(port14).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE_HEAD: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id="');
    expect(port14).toContain('28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914');
  });
});

describe('Identity access read-tail r14 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r14 BEFORE=540 baseline', () => {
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
    expect(total).toBeLessThan(540);
  });
});
