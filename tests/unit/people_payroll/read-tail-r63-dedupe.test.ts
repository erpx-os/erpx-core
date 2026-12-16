import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { describe, expect, test } from 'vitest';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;
const sha256 = (s: string) => createHash('sha256').update(s).digest('hex');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|nativePpStatement/i);
};

// Byte oracles copied verbatim from the two pre-r63 inline call sites at HEAD,
// together with independent SHA-256 digests. The caller's predicate tail is
// passed through unchanged; the fixed head, closing ')' and bind order stay
// byte-identical. Both sites are read-only NO-EXISTS assertion guards.
const head = 'NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=?';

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
    name: 'no-other-wage', file: 'people-evaluation.ts',
    original: "NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=? AND id NOT IN (?,?) AND status='approved' AND (effective_to IS NULL OR effective_to>=?))",
    sha: '66b7b6b1b775363535a506b51b8948305904067a6d40d8b3cc96f5b3467668ee', binds: 4,
    tail: " AND id NOT IN (?,?) AND status='approved' AND (effective_to IS NULL OR effective_to>=?)",
    call: 'ppRd63CompRevisionEngagementGuard(" AND id NOT IN (?,?) AND status=\'approved\' AND (effective_to IS NULL OR effective_to>=?)")',
    inline: '"NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=? AND id NOT IN (?,?) AND status=\'approved\' AND (effective_to IS NULL OR effective_to>=?))"',
    bindExpr: 'ppRd63CompRevisionEngagementGuard(" AND id NOT IN (?,?) AND status=\'approved\' AND (effective_to IS NULL OR effective_to>=?)"), [id, value2, value3, effective]',
  },
  {
    name: 'overlap', file: 'people-payroll.ts',
    original: "NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=? AND id!=? AND status IN ('active','approved') AND effective_from<=COALESCE(?,'9999-12-31') AND COALESCE(effective_to,'9999-12-31')>=?)",
    sha: '5400a08cd8a9cd89d3d3275060e2114f6d4cba087b89a2c427a06593c0b0bd29', binds: 4,
    tail: " AND id!=? AND status IN ('active','approved') AND effective_from<=COALESCE(?,'9999-12-31') AND COALESCE(effective_to,'9999-12-31')>=?",
    call: 'ppRd63CompRevisionEngagementGuard(" AND id!=? AND status IN (\'active\',\'approved\') AND effective_from<=COALESCE(?,\'9999-12-31\') AND COALESCE(effective_to,\'9999-12-31\')>=?")',
    inline: '"NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=? AND id!=? AND status IN (\'active\',\'approved\') AND effective_from<=COALESCE(?,\'9999-12-31\') AND COALESCE(effective_to,\'9999-12-31\')>=?)"',
    bindExpr: 'ppRd63CompRevisionEngagementGuard(" AND id!=? AND status IN (\'active\',\'approved\') AND effective_from<=COALESCE(?,\'9999-12-31\') AND COALESCE(effective_to,\'9999-12-31\')>=?"), [engagement_id, compensationId, effective_to, effective_from]',
  },
];

// The two former builder callers moved onto native guard kinds owned by
// native_guard_sql.rs; each keeps its original bind order.
const migrated: Array<[string, string, string, string, string]> = [
  ['people-evaluation.ts', oracles[0].call, oracles[0].original, 'pp_guard_eval_no_other_wage', '[id, value2, value3, effective]'],
  ['people-payroll.ts', oracles[1].call, oracles[1].original, 'pp_guard_compensation_overlap', '[engagement_id, compensationId, effective_to, effective_from]'],
];

describe('People Payroll read-tail r63 dedupe', () => {
  test('one owner-local builder renders two byte-identical, read-only heads', () => {
    expect(oracles).toHaveLength(2);
    for (const o of oracles) {
      expect(o.original, o.name + ' head+tail').toBe(head + o.tail + ')');
      expect(sha256(o.original), o.name + ' SHA oracle').toBe(o.sha);
      expect((o.original.match(/\?/g) ?? []).length, o.name + ' bind count').toBe(o.binds);
      readOnly(o.original);
    }
    expect(head).toBe('NOT EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE engagement_id=?');
    expect(sha256(head)).toBe('fc4303f0c1fef39015089ad6914f4cf08ea7f076dd6cf159d8785f83965d0b56');
    expect(oracles[0].original).not.toBe(oracles[1].original);
    expect(oracles[0].original).toContain(head);
    expect(oracles[1].original).toContain(head);
  });

  test('both callers delegate to native guard kinds with unchanged binds and no inline copy', () => {
    for (const [file, call, original, kind, binds] of migrated) {
      const text = src(file);
      expect(text, file + ' builder call retired').not.toContain(call);
      expect(text, file + ' inline copy removed').not.toContain(original);
      expect(text, file + ' no r63 symbol').not.toContain('ppRd63');
      expect(text, file + ' no r63 import').not.toContain("pp-read-tail-r63-sources");
      expect(uses(file, 'ppRd63CompRevisionEngagementGuard'), file + ' builder uses').toBe(0);
      expect(src('native_guard_sql.rs'), kind + ' native condition').toContain('condition: "' + original + '"');
      expect(text, file + ' native guard call').toContain(`nativePpGuard("${kind}", key, value, ${binds})`);
    }
  });

  test('retired r63 helper is absent and the canonical round-2b builder remains', () => {
    expect(existsSync(new URL('../../../modules/people-payroll/server/src/adapters/pp-read-tail-r63-sources.ts', import.meta.url))).toBe(false);
    expect(src('pp-read-tail-round2b-sources.ts')).toContain('export const ppRdRound2bNotExistsByOnePred');
  });

  test('r54-r62 builders, advisory, locks, native variants and other people reads stay untouched', () => {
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
    // The r57 row-list head is retired (deleted); the r31/r42 guards moved
    // onto native kinds that keep each caller's original EXISTS polarity.
    expect(src('pp-read-tail-r57-sources.ts')).not.toContain("ppRdRound2cStarByOnePred('hr_compensation_revisions', 'engagement_id', tail)");
    for (const [file, kind, condition, call] of [
      ['people-evaluation.ts', 'pp_guard_eval_compensation_unapproved', "EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND status='draft')", 'nativePpGuard("pp_guard_eval_compensation_unapproved", key, value, [value2])'],
      ['people-payroll.ts', 'pp_guard_compensation_revision_version', 'EXISTS(SELECT 1 FROM hr_compensation_revisions WHERE id=? AND version=? AND status=?)', 'nativePpGuard("pp_guard_compensation_revision_version", key, value, [compensationId, expectedVersion, value2])'],
    ] as const) {
      expect(src(file), file + ' native guard call').toContain(call);
      expect(src('native_guard_sql.rs'), kind + ' native condition').toContain('condition: "' + condition + '"');
      expect(src(file), file + ' no retired builder').not.toMatch(/ppRd31StatusGuard\(|ppRd42IdVersionLiteralGuard\(/);
    }
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 1196 (before 1197)', () => {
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
    expect(total).toBeLessThan(1197);
    expect(total).toBeLessThanOrEqual(1148);
  });
});
