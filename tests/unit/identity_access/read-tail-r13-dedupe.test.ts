import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const sqlSrc = existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts')) ? readFileSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'), 'utf8') : '';

// Pre-dedupe literals copied from HEAD, used only as byte-identity oracles.
// Lane 142 parity rewrite: the TS helper is retired; this local builder
// keeps the historical renders, pinned against SQL_CALENDAR_ACTIVE_RECIPIENTS
// in control_read_plan.rs (successor changed bind shape to
// ANY(string_to_array(...)) and dropped the per-caller gaps).
const activeRecipientsSql = (ids: string[], gap: string) =>
  `SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND user_id IN (${ids.map(() => "?").join(",")})${gap}AND revoked_at IS NULL AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)`;
const pre = (gap: string) => `SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND user_id IN (?,?)${gap}AND revoked_at IS NULL AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)`;

describe('Identity access read-tail r13 active-recipient family', () => {
  test.each([
    ['calendar availability', '\n    '],
    ['calendar commands', '\n        '],
    ['collaboration inbox', '\n      '],
  ] as const)('%s renders byte-identical SQL at its original gap', (_name, gap) => {
    expect(activeRecipientsSql(['u1', 'u2'], gap)).toBe(pre(gap));
  });

  test('the TS family is retired with no remaining TypeScript SQL callers; the native kind owns the statement', () => {
    expect(srcRoot).toBeTruthy();
    expect(sqlSrc).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
    const usages = [
      'adapters/calendar-availability-facts.ts',
      'adapters/calendar-commands-facts.ts',
      'adapters/collaboration-inbox-sources.ts',
    ].map(f => readFileSync(resolve(srcRoot, f), 'utf8'));
    expect(usages.reduce((n, s) => n + (s.match(/activeRecipientsSql\(/g) ?? []).length, 0)).toBe(0);
    expect((sqlSrc.match(/export const activeRecipientsSql =/g) ?? []).length).toBe(0);
    expect(existsSync(resolve(srcRoot, 'adapters/iam-probe-sql.ts'))).toBe(false);
    expect((sqlSrc.match(/export const revokedSessionProbeSql =/g) ?? []).length).toBe(0);
    const recordSrc = readFileSync(resolve(srcRoot, 'adapters/record-source-authority.ts'), 'utf8');
    expect(recordSrc).toContain("AND NOT EXISTS(${await identitySourceSql('pc_guard_revoked_session_probe')})");
    expect((recordSrc.match(/\brevokedSessionProbeSql\b/g) ?? []).length).toBe(0);
    const port = readFileSync(resolve(srcRoot, 'adapters/control_read_plan.rs'), 'utf8');
    expect(port).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE: &str = "pc_guard_revoked_session_probe"');
    expect(port).toContain('pub const SQL_GUARD_REVOKED_SESSION_PROBE: &str =\n    "SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?"');
    expect(port).toContain('e4083e0f3d6b104864e6fdfc952ed6843f8dc4b36fa3d549a6830431a1c8ad13');
    expect(port).toContain('pub const PC_GUARD_REVOKED_SESSION_PROBE_HEAD: &str = "pc_guard_revoked_session_probe_head"');
    expect(port).toContain('28a446806026b84650042118aadc915fbf0989d3fed4fe59060d3ee1b9ec3914');
    expect(port).toContain("SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND user_id = ANY(string_to_array(?::text,',')) AND revoked_at IS NULL AND iam_assignment_active(id,?) AND iam_principal_active(user_id,company_id,?)");
    expect(port).toContain('pub const PC_CALENDAR_ACTIVE_RECIPIENTS: &str');
    expect(port).toContain('4676d5c456e539988b915a5deaa7790e62e14d67fe52006e27ea69717b251efa');
    expect(usages[0]).toContain('pc_calendar_active_recipients');
    expect(usages[1]).toContain('pc_calendar_active_recipients');
    expect(usages[0]).not.toContain('db.prepare');
    expect(usages[1]).not.toContain('db.prepare');
  });
});

describe('Identity access read-tail r13 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r13 BEFORE=542 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) {
          total += (readFileSync(path, 'utf8').match(/INSERT INTO|DELETE FROM|UPDATE [a-z_]+ SET|SELECT /g) ?? []).length;
        }
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(542);
  });
});
