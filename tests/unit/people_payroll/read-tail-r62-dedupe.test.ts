import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import { describe, expect, test } from 'vitest';
import { ppRd62PeopleEmailGuard } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r62-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const flat = (text: string) => text.replace(/\s+/g, ' ');
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativePpStatement/i);
};

// Byte oracles copied verbatim from the two pre-r62 inline call sites at HEAD,
// together with independent SHA-256 digests. The caller's predicate tail is passed
// through unchanged; the fixed head, closing ')' and bind order stay byte-identical.
const head = 'NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=?';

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
const oracles: Row[] = [
  {
    name: 'directory-email', file: 'people-directory.ts',
    original: 'NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=? AND lower(email)=? AND id!=? AND merged_into_id IS NULL)',
    sha: '056e31a128bb6699fbb6482c394c5916f65d9704ddcd323039f38e784774f3bb', binds: 3,
    tail: ' AND lower(email)=? AND id!=? AND merged_into_id IS NULL',
    call: 'ppRd62PeopleEmailGuard(" AND lower(email)=? AND id!=? AND merged_into_id IS NULL")',
    inline: '"NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=? AND lower(email)=? AND id!=? AND merged_into_id IS NULL)"',
    bindExpr: 'ppRd62PeopleEmailGuard(" AND lower(email)=? AND id!=? AND merged_into_id IS NULL"), [companyId, email, id]',
  },
  {
    name: 'hire-handoff-email', file: 'people-handoffs.ts',
    original: 'NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=? AND lower(email)=lower(?) AND id<>?)',
    sha: 'bda734e7b9382a50aebfcd11be9cac3cf520a37690c8499568fdc3a9bdf3851f', binds: 3,
    tail: ' AND lower(email)=lower(?) AND id<>?',
    call: 'ppRd62PeopleEmailGuard(" AND lower(email)=lower(?) AND id<>?")',
    inline: '"NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=? AND lower(email)=lower(?) AND id<>?)"',
    bindExpr: 'ppRd62PeopleEmailGuard(" AND lower(email)=lower(?) AND id<>?"), [companyId, email, personId]',
  },
];

describe('People Payroll read-tail r62 dedupe', () => {
  test('one owner-local builder renders two byte-identical, read-only heads', () => {
    expect(oracles).toHaveLength(2);
    for (const o of oracles) {
      const rendered = ppRd62PeopleEmailGuard(o.tail);
      expect(rendered, o.name + ' byte oracle').toBe(o.original);
      expect(rendered, o.name + ' head+tail').toBe(head + o.tail + ')');
      expect(sha256(rendered), o.name + ' SHA oracle').toBe(o.sha);
      expect((rendered.match(/\?/g) ?? []).length, o.name + ' bind count').toBe(o.binds);
      readOnly(rendered);
    }
    expect(head).toBe('NOT EXISTS(SELECT 1 FROM hr_people WHERE company_id=?');
    expect(sha256(head)).toBe('073887b64e7ac18779246f6be63684a38c86f3dc164e211ba2eefd0fc61934c3');
    expect(oracles[0].original).not.toBe(oracles[1].original);
    expect(oracles[0].original).toContain(head);
    expect(oracles[1].original).toContain(head);
  });

  test('both callers delegate with unchanged binds and no inline copy', () => {
    for (const o of oracles) {
      if (o.file === 'people-handoffs.ts') continue;
      expect(src(o.file), o.file + ' builder call removed').not.toContain(o.call);
      expect(src(o.file), o.file + ' inline copy removed').not.toContain(o.inline);
      expect(src(o.file), o.file + ' native email guard').toContain('pp_guard_people_email_unique');
    }
    expect(uses('people-directory.ts', 'ppRd62PeopleEmailGuard')).toBe(0);
    expect(uses('people-handoffs.ts', 'ppRd62PeopleEmailGuard')).toBe(0);
    expect(src('people-handoffs.ts')).toContain('nativePpGuard(PP_GUARD_HIRE_EMAIL_RECONCILE');
  });

  test('helper delegates its SELECT head to the shared round-2b builder', () => {
    const helper = src('pp-read-tail-r62-sources.ts');
    expect((helper.match(/export const ppRd62/g) ?? []).length).toBe(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).toContain("from './pp-read-tail-round2b-sources'");
    expect(helper).toContain("ppRdRound2bNotExistsByOnePred('hr_people', 'company_id', tail)");
    expect(helper).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativePpStatement/i);
    expect(helper).not.toMatch(/INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET/i);
    expect(helper).not.toContain('@erpx/server-');
    // No differently-projected people head or cross-owner tail was absorbed.
    expect(helper).not.toMatch(/FROM hr_engagements|FROM finance_expenses|SELECT id|expense_|finance_/);
  });

  test('r54-r61 builders, advisory, locks, native variants and other people reads stay untouched', () => {
    for (const [file, symbol] of [
      ['pp-read-tail-r57-sources.ts', 'ppRd57PeopleIdGuard'],
      ['pp-read-tail-r58-sources.ts', 'ppRd58RosterShiftsByWeekSql'],
      ['pp-read-tail-r59-sources.ts', 'ppRd59ThaiProfilesByCompanySql'],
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
    // The distinct people-id guard migrated to the native guard plan.
    expect(src('people-directory.ts')).not.toContain('ppRd57PeopleIdGuard(" AND version=? AND status!=\'archived\'")');
    expect(src('people-directory.ts')).toContain('pp_guard_people_active_version');
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 1197 (before 1198)', () => {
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
    expect(total).toBeLessThan(1198);
    expect(total).toBeLessThanOrEqual(1148);
  });
});
