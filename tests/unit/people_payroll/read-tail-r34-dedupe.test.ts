import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
const quoted = (literal: string) => JSON.stringify(literal);

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r34 active pay group projection family dedupe', () => {
  const callers: Array<[string, string, string]> = [
    ['payroll-statutory.ts', 'country_code,currency,frequency', 'ppRd34ActivePayGroupProjection(\'country_code,currency,frequency\')'],
    ['people-payroll.ts', 'id,currency', 'ppRd34ActivePayGroupProjection(\'id,currency\')'],
    ['payroll-readiness.ts', 'overtime_multiplier_bps,proration_method', 'ppRd34ActivePayGroupProjection(\'overtime_multiplier_bps,proration_method\')'],
    ['people-handoffs.ts', 'id,currency,frequency', 'ppRd34ActivePayGroupProjection(\'id,currency,frequency\')'],
  ];

  test('the Rust registries own one byte-identical read-only projection literal per former caller', () => {
    const reads = src('native_read_sql.rs');
    for (const [, cols] of callers) {
      const literal = `SELECT ${cols} FROM hr_pay_groups WHERE id=? AND company_id=? AND status='active'`;
      readOnly(literal);
      // The statutory instance lives in the lane-8 owner with $n binds.
      if (cols === 'country_code,currency,frequency') {
        expect(src('native_lane_8/postgres.rs')).toContain('SELECT country_code,currency,frequency FROM hr_pay_groups WHERE id=$1 AND company_id=$2 AND status=\'active\'');
      } else {
        expect(reads).toContain(quoted(literal));
      }
    }
  });

  // payroll-statutory, people-payroll and payroll-readiness retired their local
  // pay-group projection reads to native People Payroll read kinds in earlier waves.
  const native = new Set(['payroll-statutory.ts', 'people-payroll.ts', 'payroll-readiness.ts', 'people-handoffs.ts']);

  test('each TypeScript caller keeps no local copy and no builder reference', () => {
    for (const [name, cols] of callers) {
      const literal = `SELECT ${cols} FROM hr_pay_groups WHERE id=? AND company_id=? AND status='active'`;
      expect(src(name), name).not.toContain(`"${literal}"`);
      expect(src(name), name).not.toContain(`'${literal}'`);
      expect(uses(name, 'ppRd34ActivePayGroupProjection\\(')).toBe(0);
    }
  });

  test('lock-bearing reads, the retired r23 currency guard and the payroll-readiness EXISTS guard stay byte-identical', () => {
    const literal = "EXISTS(SELECT 1 FROM hr_pay_groups WHERE id=? AND company_id=? AND currency=? AND status='active')";
    const gs = src('native_guard_sql.rs');
    const at = gs.indexOf(`condition: "${literal}"`);
    expect(at).toBeGreaterThanOrEqual(0);
    expect(gs.slice(at, at + literal.length + 120)).toContain('bind_count: 3,');
    expect(src('pp-read-tail-r23-sources.ts')).not.toContain('PP_RD23_HR_PAY_GROUPS_ACTIVE_CURRENCY_GUARD');
    expect(src('payroll-readiness.ts')).toContain('nativePpGuard(PP_GUARD_READINESS_PAY_GROUP_VERSION');
    expect(src('pp-read-tail-r37-sources.ts')).not.toContain('ppRd37StatusGuard5');
    expect(src('people-handoffs.ts')).toContain('"pp_guard_pay_group_currency"');
    expect(src('people-payroll.ts')).toContain('"pp_guard_pay_group_currency"');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-handoffs.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
  });

  test('worktree SELECT count is strictly lower than the recorded 1393 r33 baseline', () => {
    const root = new URL('../../../modules/people-payroll/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(1393);
    expect(total).toBe(14);
  });
});
