import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { ppRdRound2cStarByOnePred } from '../../../modules/people-payroll/server/src/adapters/pp-read-tail-round2c-sources';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');

describe('People Payroll read-tail r59 retirement', () => {
  test('the retired r59 helper is absent and the canonical round-2c builder owns the head', () => {
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r59-sources.ts', import.meta.url))).toBe(false);
    const root = new URL('../../../modules/people-payroll/server/src/adapters/', import.meta.url);
    for (const entry of readdirSync(root, { withFileTypes: true }) as Dirent[]) {
      if (!entry.name.endsWith('.ts')) continue;
      expect(readFileSync(new URL(entry.name, root), 'utf8'), entry.name).not.toContain('ppRd59ThaiProfilesByCompanySql');
    }
    expect(ppRdRound2cStarByOnePred('hr_thai_payroll_profiles', 'company_id', " AND engagement_id=? AND tax_year=? AND status='approved' AND effective_from<=? AND effective_to>=?")).toBe(
      "SELECT * FROM hr_thai_payroll_profiles WHERE company_id=? AND engagement_id=? AND tax_year=? AND status='approved' AND effective_from<=? AND effective_to>=?",
    );
    expect(src('payroll-statutory.ts')).toContain('thaiProfilesOptional');
  });

  test('r54-r58 builders, advisory, locks, native kinds and cross-owner tails stay untouched', () => {
    expect(src('pp-read-tail-r57-sources.ts')).toContain('export const ppRd57PeopleIdGuard');
    expect(src('pp-read-tail-r58-sources.ts')).toContain('export const ppRd58RosterShiftsByWeekSql');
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

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 1200 (before 1201)', () => {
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
    expect(total).toBeLessThan(1201);
    expect(total).toBeLessThanOrEqual(1146);
  });
});
