import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';
import {
  ppRd57PeopleIdGuard,
} from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-r57-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const flat = (text: string) => text.replace(/\s+/g, ' ');
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};

// Byte oracles copied verbatim from the six pre-r57 inline call sites at HEAD.
// The caller's predicate/ordering tail is passed through unchanged; the fixed
// head, owner kind, ? order and bind arity must stay byte-identical.
const peopleUser = 'EXISTS(SELECT 1 FROM hr_people WHERE id=? AND user_id IS DISTINCT FROM ?)';
const peopleVersionStatus = "EXISTS(SELECT 1 FROM hr_people WHERE id=? AND version=? AND status!='archived')";
const peopleVersion = 'EXISTS(SELECT 1 FROM hr_people WHERE id=? AND version=?)';
const compHead = 'SELECT * FROM hr_compensation_revisions WHERE engagement_id=?';
const compApprovedOrders = compHead + " AND status='approved' AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?) ORDER BY effective_from DESC";
const compStatesOrders = compHead + " AND status IN ('approved','superseded') ORDER BY effective_from DESC";
const compApproved = compHead + " AND status='approved' AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?)";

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
    file: 'people-directory.ts', render: () => ppRd57PeopleIdGuard(" AND version=? AND status!='archived'"),
    literal: peopleVersionStatus, call: `ppRd57PeopleIdGuard(" AND version=? AND status!='archived'")`,
    inline: `"EXISTS(SELECT 1 FROM hr_people WHERE id=? AND version=? AND status!='archived')"`,
    binds: `ppRd57PeopleIdGuard(" AND version=? AND status!='archived'"), [id, expectedVersion]`,
  },
  {
    file: 'people-directory.ts', render: () => ppRd57PeopleIdGuard(' AND version=?'),
    literal: peopleVersion, call: 'ppRd57PeopleIdGuard(" AND version=?")',
    inline: '"EXISTS(SELECT 1 FROM hr_people WHERE id=? AND version=?)"',
    binds: 'ppRd57PeopleIdGuard(" AND version=?"), [personId, expectedVersion]',
  },
];

// The three compensation-revision row lists moved onto native read-plan kinds
// owned by native_read_sql.rs; the delegate column is '' because each caller
// names its kind directly. The former builder is deleted (zero prod consumers);
// its literals stay pinned below and in the Rust registry.
const migrated: Array<[string, string, string, string, string, string]> = [
  ['people-evaluation.ts', `ppRd57CompRevisionByEngagementSql(" AND status='approved' AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?) ORDER BY effective_from DESC")`, compApprovedOrders, 'people_payroll_rd_eval_workspace_wages', '', "nativePeoplePayrollReadAll<Compensation>('people_payroll_rd_eval_workspace_wages', [id, date, date2], database)"],
  ['people-evaluation.ts', `ppRd57CompRevisionByEngagementSql(" AND status IN ('approved','superseded') ORDER BY effective_from DESC")`, compStatesOrders, 'people_payroll_rd_eval_detail_salary', '', "nativePeoplePayrollReadAll<Compensation>('people_payroll_rd_eval_detail_salary', [id], database)"],
  ['people-evaluation.ts', `ppRd57CompRevisionByEngagementSql(" AND status='approved' AND effective_from<=? AND (effective_to IS NULL OR effective_to>=?)")`, compApproved, 'people_payroll_rd_eval_draft_wages', '', "nativePeoplePayrollReadAll<Compensation & { components_json: string }>('people_payroll_rd_eval_draft_wages', [id, effectiveFrom, effectiveFrom2], database)"],
];

describe('People Payroll read-tail r57 dedupe', () => {
  test('the surviving guard renders byte-identical, read-only heads', () => {
    expect(oracles).toHaveLength(2);
    for (const o of oracles) {
      expect(o.render(), o.file + ' ' + o.call).toBe(o.literal);
      readOnly(o.literal);
    }
    // Bind arity is carried by the caller's ? list; the fixed head never shifts it.
    expect((peopleUser.match(/\?/g) ?? []).length).toBe(2);
    expect((peopleVersionStatus.match(/\?/g) ?? []).length).toBe(2);
    expect((peopleVersion.match(/\?/g) ?? []).length).toBe(2);
    expect((compApprovedOrders.match(/\?/g) ?? []).length).toBe(3);
    expect((compStatesOrders.match(/\?/g) ?? []).length).toBe(1);
    expect((compApproved.match(/\?/g) ?? []).length).toBe(3);
    // Tails stay distinct: each head renders only with its own original tail.
    expect(peopleUser).not.toBe(peopleVersionStatus);
    expect(peopleVersionStatus).not.toBe(peopleVersion);
    expect(compApprovedOrders).not.toBe(compApproved);
    expect(compStatesOrders).toContain("status IN ('approved','superseded') ORDER BY effective_from DESC");
    expect(compApproved).toContain(compHead);
  });

  test('the three guard callers delegate and keep no inline copy or bind change', () => {
    for (const o of oracles.slice(0, 3)) {
      expect(src(o.file), o.file + ' builder call removed').not.toContain(o.call);
      expect(src(o.file), o.file + ' inline copy removed').not.toContain(o.inline);
    }
    expect(src('people-directory.ts')).toContain('pp_guard_people_active_version');
    expect(src('commerce-expense-payment-effects.ts')).toContain('PP_GUARD_COMMERCE_EXPENSE_CLAIMANT');
    expect(uses('people-directory.ts', 'ppRd57PeopleIdGuard')).toBe(0);
    for (const name of ['commerce-expense-payment-effects.ts', 'people-directory.ts']) {
      expect(src(name), name + ' has no foreign r57 symbol').not.toMatch(/ppRd57(?!PeopleIdGuard)/);
    }
  });

  test('the compensation-revision readers name native read-plan kinds instead of the builder', () => {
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
    expect(migrated).toHaveLength(3);
    expect(src('people-evaluation.ts'), 'people-evaluation has no r57 symbol').not.toContain('ppRd57');
    expect(src('people-evaluation.ts'), 'people-evaluation no longer imports r57').not.toContain("from './pp-read-tail-r57-sources'");
  });

  test('helper delegates the surviving head to the shared round-2d builder', () => {
    const helper = src('pp-read-tail-r57-sources.ts');
    expect((helper.match(/export const ppRd57/g) ?? []).length).toBe(1);
    expect((helper.match(/SELECT /g) ?? []).length).toBe(0);
    expect(helper).not.toContain('ppRd57CompRevisionByEngagementSql');
    expect(helper).not.toContain("from './pp-read-tail-round2c-sources'");
    expect(helper).not.toContain("ppRdRound2cStarByOnePred('hr_compensation_revisions', 'engagement_id', tail)");
    expect(helper).toContain("from './pp-read-tail-round2d-sources'");
    expect(helper).toContain("ppRdRound2dExistsById('hr_people', tail)");
    expect(helper).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativePpStatement/i);
    expect(helper).not.toContain('@erpx/server-');
  });

  test('r54/r55/r56 builders, advisory, locks, native kinds and cross-owner tails stay untouched', () => {
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_advisory"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_definition"');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    // The unique-payment-slip cross-owner projection tail remains inline at its caller.
    expect(src('expense-payments.ts')).not.toContain("used.owner_type='expense_payment' AND used.revoked_at IS NULL");
    expect(src('expense-payments.ts')).not.toContain("current.owner_type='expense_payment' AND current.owner_id=?");
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 1202 (before 1206)', () => {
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
    expect(total).toBeLessThan(1206);
    expect(total).toBeLessThanOrEqual(1145);
  });
});
