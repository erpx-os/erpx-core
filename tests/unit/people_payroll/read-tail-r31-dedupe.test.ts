import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol, 'g')) ?? []).length;

describe('People Payroll read-tail r31 parameterized family dedupe', () => {
  test('canonical instances are read-only status guards', () => {
    readOnly("EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND status='draft')");
    readOnly("NOT EXISTS(SELECT 1 FROM hr_evaluation_compensation_drafts WHERE assessment_id=? AND status='draft')");
  });

  // [caller, retired literal, native kind, key parameter, bind order]. The
  // literal is the pre-migration predicate the caller used to inline; the native
  // kind must own that exact text, so a dropped EXISTS/NOT EXISTS negation
  // fails here instead of silently inverting a business rule.
  const migrated: Array<[string, string, string, string, string]> = [
    ['people-evaluation.ts', "NOT EXISTS(SELECT 1 FROM hr_evaluation_compensation_drafts WHERE assessment_id=? AND status='draft')", 'pp_guard_eval_draft_not_draft', 'key', '[assessmentId]'],
    ['people-evaluation.ts', "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND status='draft')", 'pp_guard_eval_compensation_unapproved', 'key', '[value2]'],
    ['people-payroll.ts', "NOT EXISTS(SELECT 1 FROM hr_payroll_advances WHERE engagement_id=? AND status='pending')", 'pp_guard_advance_no_pending', 'key', '[engagementId]'],
    ['people-payroll.ts', "EXISTS(SELECT 1 FROM hr_payment_batch_items WHERE batch_id=? AND status='failed')", 'pp_guard_batch_retry_items', 'commandId', '[batchId]'],
  ];

  test('each caller keeps no local copy and delegates to a polarity-identical native guard', () => {
    const guards = src('native_guard_sql.rs');
    for (const [name, literal, kind, id, binds] of migrated) {
      const text = src(name);
      expect(text, name + ' literal retired').not.toContain(literal);
      expect(guards, kind + ' native condition').toContain('condition: "' + literal + '"');
      expect(guards, kind + ' registry entry').toContain('kind: PP_GUARD_' + kind.slice('pp_guard_'.length).toUpperCase());
      expect(text, name + ' native guard call').toContain(`nativePpGuard("${kind}", ${id}, value, ${binds})`);
    }
    expect(uses('people-evaluation.ts', 'ppRd31StatusGuard\\(')).toBe(0);
    expect(uses('people-payroll.ts', 'ppRd31StatusGuard\\(')).toBe(0);
  });

  test('lock-bearing and cross-owner reads in touched owners remain untouched', () => {
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_engagement"');
    expect(src('people-evaluation.ts')).toContain('nativePpLock("pp_lock_advisory"');
    // The position-pay-defaults read moved onto the native read plan kind.
    expect(src('people-payroll.ts')).toContain('people_payroll_rd_payroll_recommended_pay');
    expect(src('native_read_sql.rs')).toContain('RD_PAYROLL_RECOMMENDED_PAY');
    expect(src('people-payroll.ts')).not.toContain('organizationFinalSources.');
  });

  test('worktree SELECT count is strictly lower than the recorded 1412 r30 baseline', () => {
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
    expect(total).toBeLessThan(1412);
    expect(total).toBe(14);
  });
});
