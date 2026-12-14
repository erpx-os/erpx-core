import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).toMatch(/^EXISTS\(/);
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;

// Byte oracles captured verbatim from the pre-r54 inline call sites at HEAD.
// Each tail split is the exact argument pair the site now passes to the builder.
const g147 = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status='approved' AND version=? AND input_digest IS NOT NULL)";
const g174 = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND revision=? AND input_digest=? AND status IN ('preview','in_review','approved'))";
const g14 = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status IN ('draft','calculating','failed','preview') AND submitted_by IS NULL)";
const g23 = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND version=? AND status IN ('draft','calculating','preview','failed') AND (submitted_by IS NULL OR status='calculating' AND approved_by IS NULL))";

type Row = {
  file: string;
  guard: string;
  tail: [string, string];
  literal: string;
  binds: string[];
  call: string;
  bindCall: string;
};

// Binds are the original arrays in original order; ? count is checked against them.
const oracles: Row[] = [
  {
    file: 'people-payroll.ts', guard: 'guard147',
    tail: ["status='approved' AND version=? AND input_digest", ' IS NOT NULL'],
    literal: g147, binds: ['runId', 'companyId', 'expectedVersion'],
    call: 'ppRd54RunEvidenceGuard("status=\'approved\' AND version=? AND input_digest", " IS NOT NULL")',
    bindCall: '[runId, companyId, expectedVersion]',
  },
  {
    file: 'people-payroll.ts', guard: 'guard174',
    tail: ["revision=? AND input_digest=? AND status IN ('preview','in_review','approved')", ''],
    literal: g174, binds: ['runId', 'companyId', 'revision', 'input_digest'],
    call: "ppRd54RunEvidenceGuard(\"revision=? AND input_digest=? AND status IN ('preview','in_review','approved')\", \"\")",
    bindCall: '[runId, companyId, revision, input_digest]',
  },
  {
    file: 'payroll-adjustments.ts', guard: 'guard14',
    tail: ["version=? AND status IN ('draft','calculating','failed','preview') AND submitted_by", ' IS NULL'],
    literal: g14, binds: ['runId', 'companyId', 'expectedVersion'],
    call: "ppRd54RunEvidenceGuard(\"version=? AND status IN ('draft','calculating','failed','preview') AND submitted_by\", \" IS NULL\")",
    bindCall: '[runId, companyId, expectedVersion]',
  },
  {
    file: 'payroll-adjustments.ts', guard: 'guard23',
    tail: ["version=? AND status IN ('draft','calculating','preview','failed') AND (submitted_by IS NULL OR status='calculating' AND approved_by IS NULL)", ''],
    literal: g23, binds: ['id', 'companyId', 'version'],
    call: "ppRd54RunEvidenceGuard(\"version=? AND status IN ('draft','calculating','preview','failed') AND (submitted_by IS NULL OR status='calculating' AND approved_by IS NULL)\", \"\")",
    bindCall: '[id, companyId, version]',
  },
];

// The four former builder callers moved onto native guard kinds owned by
// native_guard_sql.rs; each keeps its original bind order.
const migrated: Array<[string, string, string, string, string]> = [
  ['people-payroll.ts', 'ppRd54RunEvidenceGuard("status=\'approved\' AND version=? AND input_digest", " IS NOT NULL")', g147, 'pp_guard_run_evidence_approved', '[runId, companyId, expectedVersion]'],
  ['people-payroll.ts', 'ppRd54RunEvidenceGuard("revision=? AND input_digest=? AND status IN (\'preview\',\'in_review\',\'approved\')", "")', g174, 'pp_guard_run_evidence_revision', '[runId, companyId, revision, input_digest]'],
  ['payroll-adjustments.ts', 'ppRd54RunEvidenceGuard("version=? AND status IN (\'draft\',\'calculating\',\'failed\',\'preview\') AND submitted_by", " IS NULL")', g14, 'pp_guard_adjustment_edit_version', '[runId, companyId, expectedVersion]'],
  ['payroll-adjustments.ts', 'ppRd54RunEvidenceGuard("version=? AND status IN (\'draft\',\'calculating\',\'preview\',\'failed\') AND (submitted_by IS NULL OR status=\'calculating\' AND approved_by IS NULL)", "")', g23, 'pp_guard_adjustment_run_version', '[id, companyId, version]'],
];

describe('People Payroll read-tail r54 dedupe', () => {
  test('the Rust guard registry owns four byte-identical, read-only, EXISTS-only guards', () => {
    const guards = src('native_guard_sql.rs');
    for (const o of oracles) {
      expect(guards, o.file + ' ' + o.guard).toContain(`condition: "${o.literal}"`);
      expect((o.literal.match(/\?/g) ?? []).length, o.guard + ' bind arity').toBe(o.binds.length);
      readOnly(o.literal);
    }
    expect(oracles.length).toBe(4);
    // Exact status-list ordering and NULL tails are preserved, not normalized.
    expect(g14).toContain("('draft','calculating','failed','preview')");
    expect(g23).toContain("('draft','calculating','preview','failed')");
    expect(g14).not.toContain("('draft','calculating','preview','failed')");
    expect(g23).not.toContain("('draft','calculating','failed','preview')");
    expect(g147).toContain('input_digest IS NOT NULL)');
    expect(g174).toContain("status IN ('preview','in_review','approved'))");
  });

  test('all four callers name a native guard kind and keep no inline copy or bind change', () => {
    const guards = src('native_guard_sql.rs');
    for (const [file, call, literal, kind, binds] of migrated) {
      const text = src(file);
      expect(text, file + ' builder call removed').not.toContain(call);
      expect(text, file + ' inline copy removed').not.toContain(literal);
      expect(guards, kind + ' owned by native guard plan').toContain(`condition: "${literal}"`);
      expect(text, file + ' names the guard kind').toContain(`nativePpGuard("${kind}"`);
      expect(text, file + ' binds unchanged').toContain(binds);
    }
    expect(uses('people-payroll.ts', 'ppRd54RunEvidenceGuard')).toBe(0);
    expect(uses('payroll-adjustments.ts', 'ppRd54RunEvidenceGuard')).toBe(0);
    for (const name of ['people-payroll.ts', 'payroll-adjustments.ts']) {
      expect(src(name), name + ' has no r54 symbol').not.toMatch(/ppRd54/);
    }
  });

  test('r21/r24/r37 guards, locks and native sources stay byte-identical and untouched', () => {
    expect(src('pp-read-tail-r21-sources.ts')).not.toContain('ppRd21IdCompanyStatusVersionGuard');
    expect(src('pp-read-tail-r21-sources.ts')).not.toContain('ppRd21IdVersionStatusGuard');
    expect(src('pp-read-tail-r24-sources.ts')).not.toContain('PP_RD24_APPROVED_RUN_EVIDENCE_GUARD');
    expect(src('native_guard_sql.rs')).toContain('EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=? AND company_id=? AND status=\'approved\' AND version=? AND revision=? AND input_digest=?)');
    expect(src('pp-read-tail-r37-sources.ts')).not.toContain('ppRd37StatusGuard5');
    expect(src('pp-read-tail-r37-sources.ts')).not.toContain('ppRd37IdVersionInGuard');
    // The r67 native cutover retired the r37 recovery-status family: r37 keeps no copy and
    // native_guard_sql.rs owns the parameterized recovery review guard instead.
    expect(src('pp-read-tail-r37-sources.ts')).not.toContain('hr_payroll_recoveries');
    expect(src('native_guard_sql.rs')).toContain('EXISTS(SELECT 1 FROM hr_payroll_recoveries WHERE id=? AND company_id=? AND version=? AND status=?)');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_payroll_run_row"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpStatement');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1217', () => {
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
    expect(total).toBeLessThan(1217);
    expect(total).toBe(14);
  });
});
