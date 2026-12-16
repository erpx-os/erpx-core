import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { ppRd58RosterShiftsByWeekSql } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r58-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

// Byte oracles copied verbatim from the two pre-r58 inline call sites at HEAD.
// The caller's state/ORDER BY tail is passed through unchanged; the fixed head,
// projection, ? order and bind arity must stay byte-identical.
const shiftHead = 'SELECT * FROM people_roster_shifts WHERE week_id=?';
const activeOrdered = shiftHead + " AND state='active' ORDER BY starts_at,id";
const active = shiftHead + " AND state='active'";

type Row = {
  file: string;
  render: () => string;
  literal: string;
  call: string;
  inline: string;
  binds: string;
};

// Binds are the original call-site arrays/tuples, in original order; ? count is checked.
const oracles: Row[] = [
  {
    file: 'people-roster.ts', render: () => ppRd58RosterShiftsByWeekSql(" AND state='active' ORDER BY starts_at,id"),
    literal: activeOrdered, call: 'ppRd58RosterShiftsByWeekSql(" AND state=\'active\' ORDER BY starts_at,id")',
    inline: '"SELECT * FROM people_roster_shifts WHERE week_id=? AND state=\'active\' ORDER BY starts_at,id"',
    binds: 'ppRd58RosterShiftsByWeekSql(" AND state=\'active\' ORDER BY starts_at,id")).bind(fact0).all<RosterShift>()',
  },
  {
    file: 'people-roster.ts', render: () => ppRd58RosterShiftsByWeekSql(" AND state='active'"),
    literal: active, call: 'ppRd58RosterShiftsByWeekSql(" AND state=\'active\'")',
    inline: '"SELECT * FROM people_roster_shifts WHERE week_id=? AND state=\'active\'"',
    binds: 'ppRd58RosterShiftsByWeekSql(" AND state=\'active\'")).bind(fact0).all<RosterShift>()',
  },
];

// Both roster-shift readers moved onto native read-plan kinds owned by
// native_read_sql.rs; the delegate column is '' because each caller names its
// kind directly. The builder is unchanged and its import stays dormant.
const migrated: Array<[string, string, string, string, string, string]> = [
  ['people-roster.ts', oracles[0].call, activeOrdered, 'people_payroll_rd_roster_shifts_active_order', '', "nativePeoplePayrollReadAll<RosterShift>('people_payroll_rd_roster_shifts_active_order', [fact0], database)"],
  ['people-roster.ts', oracles[1].call, active, 'people_payroll_rd_roster_shifts_active', '', "nativePeoplePayrollReadAll<RosterShift>('people_payroll_rd_roster_shifts_active', [fact0], database)"],
];

describe('People Payroll read-tail r58 dedupe', () => {
  test('one owner-local builder renders two byte-identical, read-only heads', () => {
    expect(oracles).toHaveLength(2);
    for (const o of oracles) {
      expect(o.render(), o.file + ' ' + o.call).toBe(o.literal);
      readOnly(o.literal);
    }
    // Bind arity is carried by the caller's ? list; the fixed head never shifts it.
    expect((activeOrdered.match(/\?/g) ?? []).length).toBe(1);
    expect((active.match(/\?/g) ?? []).length).toBe(1);
    // Tails stay distinct: each head renders only with its own original tail.
    expect(activeOrdered).not.toBe(active);
    expect(activeOrdered).toContain(shiftHead + " AND state='active' ORDER BY starts_at,id");
    expect(active).toContain(shiftHead);
    expect(shiftHead).toBe('SELECT * FROM people_roster_shifts WHERE week_id=?');
  });

  test('the caller names native read-plan kinds and keeps no inline copy or bind change', () => {
    const reads = src('native_read_sql.rs');
    const exported = src('native-people-payroll-read.ts');
    for (const [file, call, absent, kind, delegate, shape] of migrated) {
      const text = src(file);
      const value = kind.startsWith('people_payroll_rd_') ? kind : exported.match(new RegExp(`export const ${kind} = '([^']+)'`))?.[1];
      expect(value, kind).toBeTruthy();
      if (kind.startsWith('people_payroll_rd_')) {
        expect(exported, kind).not.toContain(`export const ${kind.toUpperCase()} = '`);
      }
      expect(text, file + ' builder call removed').not.toContain(call);
      expect(text, file + ' inline copy removed').not.toContain(absent);
      expect(reads, file + ' native owner owns the retired literal').toContain(`sql: "${absent}"`);
      const reached = delegate ? src(delegate) : text;
      expect(reached, file + ' native read kind').toContain(kind);
      expect(text, file + ' binds unchanged').toContain(shape);
    }
    expect(migrated).toHaveLength(2);
    // The builder import stays dormant: no call site of the symbol remains.
    const body = src('people-roster.ts').split('\n').filter((line) => !/^import /.test(line.trim())).join('\n');
    expect(uses('people-roster.ts', 'ppRd58RosterShiftsByWeekSql')).toBe(0);
    expect((body.match(/ppRd58RosterShiftsByWeekSql/g) ?? []).length).toBe(0);
    expect(src('people-roster.ts'), 'people-roster has no foreign r58 symbol').not.toMatch(/ppRd58(?!RosterShiftsByWeekSql)/);
  });

  test('helper delegates its SELECT head to the shared round-2c builder', () => {
    const helper = src('pp-read-tail-r58-sources.ts');
    expect((helper.match(/export const ppRd58/g) ?? []).length).toBe(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).toContain("from './pp-read-tail-round2c-sources'");
    expect(helper).toContain("ppRdRound2cStarByOnePred('people_roster_shifts', 'week_id', tail)");
    expect(helper).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativePpStatement/i);
    expect(helper).not.toContain('@erpx/server-');
    expect(helper).not.toMatch(/financeProjectionSources|commerceProjectionSources|identity_accessProjectionSources|workflowProjectionSources/);
  });

  test('r54/r55/r56/r57 builders, advisory, locks, native kinds and cross-owner tails stay untouched', () => {
    expect(src('pp-read-tail-r57-sources.ts')).toContain('export const ppRd57PeopleIdGuard');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_advisory"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_definition"');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    // The unique-payment-slip projection tail retired to the native slip-owner guard.
    expect(src('expense-payments.ts')).not.toContain("used.owner_type='expense_payment' AND used.revoked_at IS NULL");
    expect(src('expense-payments.ts')).not.toContain("current.owner_type='expense_payment' AND current.owner_id=?");
    expect(src('expense-payments.ts')).toContain('nativePpGuard("pp_guard_expense_payment_slip_owner", key, "slip-owner", [attachmentId, id])');
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 1201 (before 1202)', () => {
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
    expect(total).toBeLessThan(1202);
    expect(total).toBeLessThanOrEqual(1146);
  });
});
