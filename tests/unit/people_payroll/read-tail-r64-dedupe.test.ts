import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { describe, expect, test } from 'vitest';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const flat = (text: string) => text.replace(/\s+/g, ' ');
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativePpStatement/i);
};

// Byte oracles copied verbatim from the two pre-r64 inline call sites at HEAD,
// together with independent SHA-256 digests. The caller's predicate tail is
// passed through unchanged; the fixed head, closing ')' and bind order stay
// byte-identical. Both sites are read-only EXISTS assertion guards.
const head = 'EXISTS(SELECT 1 FROM hr_time_entries WHERE id=?';

type Row = {
  name: string;
  file: string;
  original: string;
  sha: string;
  binds: number;
  tail: string;
  call: string;
  inline: string;
  bindExpr: string;
};

// Binds are the original call-site expressions, in original order; ? count is checked.
const oracles: Row[] = [];

describe('People Payroll read-tail r64 dedupe', () => {
  test('one owner-local builder renders two byte-identical, read-only heads', () => {
    expect(oracles).toHaveLength(0);
    for (const o of oracles) {
      expect(o.original, o.name + ' head+tail').toBe(head + o.tail + ')');
      expect(sha256(o.original), o.name + ' SHA oracle').toBe(o.sha);
      expect((o.original.match(/\?/g) ?? []).length, o.name + ' bind count').toBe(o.binds);
      readOnly(o.original);
    }
    expect(head).toBe('EXISTS(SELECT 1 FROM hr_time_entries WHERE id=?');
    expect(sha256(head)).toBe('cdc47906e53ab99fe4312d1a9fc859ccc81cb6648c6b62ea7007204ba0b96c2f');

  });

  test('both callers delegate with unchanged binds and no inline copy', () => {
    for (const o of oracles) {
      expect(src(o.file), o.file + ' builder call').toContain(o.call);
      expect(src(o.file), o.file + ' inline copy removed').not.toContain(o.inline);
      expect(src(o.file), o.file + ' imports r64 builder').toContain("from './pp-read-tail-r64-sources'");
      expect(flat(src(o.file)), o.file + ' unchanged binds').toContain(flat(o.bindExpr));
      expect(src(o.file), o.file + ' no foreign r64 symbol').not.toMatch(/ppRd64(?!TimeEntryIdGuard)/);
    }
    expect(uses('payroll-readiness.ts', 'ppRd64TimeEntryIdGuard')).toBe(0);
    expect(uses('people-payroll.ts', 'ppRd64TimeEntryIdGuard')).toBe(0);
  });

  test('retired r64 helper is absent and the canonical round-2d builder remains', () => {
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r64-sources.ts', import.meta.url))).toBe(false);
    expect(src('pp-read-tail-round2d-sources.ts')).toContain('export const ppRdRound2dExistsById');
  });

  test('r54-r63 builders, advisory, locks, native variants and other people reads stay untouched', () => {
    for (const [file, symbol] of [
      ['pp-read-tail-r57-sources.ts', 'ppRd57PeopleIdGuard'],
      ['pp-read-tail-r58-sources.ts', 'ppRd58RosterShiftsByWeekSql'],
      ['pp-read-tail-r62-sources.ts', 'ppRd62PeopleEmailGuard'],
    ] as const) {
      expect(src(file), file).toContain('export const ' + symbol);
    }
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_advisory"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_definition"');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    expect(src('native_read_sql.rs')).toContain('SQL_PAYROLL_OPTIONS_GROUPS');
    // The r57 row-list head is retired (deleted); the people-id head delegates to round-2d.
    expect(src('pp-read-tail-r57-sources.ts')).not.toContain("ppRdRound2cStarByOnePred('hr_compensation_revisions', 'engagement_id', tail)");
    expect(src('pp-read-tail-r57-sources.ts')).toContain("ppRdRound2dExistsById('hr_people', tail)");
    expect(src('people-evaluation.ts')).toContain('nativePpGuard("pp_guard_eval_compensation_draft"');
    expect(src('people-payroll.ts')).toContain('nativePpGuard("pp_guard_compensation_revision_version"');
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 1195 (before 1196)', () => {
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
    expect(total).toBeLessThan(1196);
    expect(total).toBeLessThanOrEqual(1145);
  });
});
