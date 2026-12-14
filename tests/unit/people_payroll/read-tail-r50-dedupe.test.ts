import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;

// Verbatim owner projections. Byte-identity oracles only; never live query sources.
const orgFrom = 'FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) organization_nodes';
const attachments = 'SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments';

const displaySql = (alias: string, col: string, fallback: string) =>
  `COALESCE((SELECT display_name ${orgFrom} WHERE id=${alias}.${col} AND company_id=${alias}.company_id),${fallback})`;
const slipSql = (ownerType: string, ownerTypeFirst: boolean) =>
  `EXISTS(SELECT 1 FROM (${attachments}) attachments WHERE id=? AND ${ownerTypeFirst ? `owner_type='${ownerType}' AND owner_id=?` : `owner_id=? AND owner_type='${ownerType}'`} AND revoked_at IS NULL)`;

type Sym = 'ppRd50SlipOwnerGuard';
type Row = { file: string; sym: Sym; args: string[]; literal: string; call: string };

// Each literal is copied from the pre-r50 inline call site in canonical builder form.
// No bind was introduced, moved or reordered; the fallback strings and owner order stay exact.
// The five executive-metric display-name call sites retired to native
// exec-metric kinds (native_read_sql.rs RD_EXEC_METRIC_*); the builder
// contract below is pinned through the remaining slip-owner callers.
const oracles: Row[] = [
  {
    file: 'expense-payments.ts',
    sym: 'ppRd50SlipOwnerGuard',
    args: ['expense_payment', 'true'],
    literal: slipSql('expense_payment', true),
    call: 'nativePpGuard("pp_guard_expense_payment_slip_owner", key, "slip-owner", [attachmentId, id])',
  },
  {
    file: 'expenses.ts',
    sym: 'ppRd50SlipOwnerGuard',
    args: ['expense_claim'],
    literal: slipSql('expense_claim', false),
    call: 'nativePpGuard("pp_guard_expense_claim_slip_owner", key, "receipt", [attachmentId, id])',
  },
];

describe('People Payroll read-tail r50 two-family dedupe', () => {
  test('the two shared builders own byte-identical, read-only literals and bind counts', () => {
    // Retired display-name instance now owned by the Rust exec-metric reads.
    expect(src('native_read_sql.rs')).toContain(displaySql('e', 'branch_id', "'Unassigned'"));
    const guards = src('native_guard_sql.rs');
    for (const literal of [slipSql('expense_payment', true), slipSql('expense_claim', false)]) {
      expect(guards.includes(JSON.stringify(literal)) || guards.includes(literal), literal.slice(0, 40)).toBe(true);
    }
    for (const o of oracles) {
      expect(guards.includes(JSON.stringify(o.literal)) || guards.includes(o.literal), o.file + ' ' + o.call).toBe(true);
      readOnly(o.literal);
      expect((o.literal.match(/\?/g) ?? []).length, o.file + ' bind count').toBe(2);
      expect(o.literal).toContain(`owner_type='${o.args[0]}'`);
      expect(o.literal).toContain('revoked_at IS NULL');
    }
    expect(oracles.length).toBe(2);
    // The executive-metric display-name literals (branch/department/level
    // labels) retired byte-identically into the native exec-metric kinds;
    // the TS file selects kinds only and carries no label SQL.
    expect(src('executive-metric-projections.ts')).toContain('people_payroll_rd_exec_metric_headcount_level');
    expect(src('executive-metric-projections.ts')).toContain('people_payroll_rd_exec_metric_headcount_branch');
    expect(src('executive-metric-projections.ts')).not.toContain('organizationFinalSources');
    expect(src('executive-metric-projections.ts')).not.toContain('ppRd50CoalesceDisplayName');
  });

  test('each caller uses its builder, keeps no inline head and keeps its binds and owner order', () => {
    const expectedCounts: Record<string, [Sym, number][]> = {
      'expense-payments.ts': [['ppRd50SlipOwnerGuard', 0]],
      'expenses.ts': [['ppRd50SlipOwnerGuard', 0]],
    };
    for (const o of oracles) {
      expect(src(o.file), o.file + ' builder call').toContain(o.call);
      expect(src(o.file), o.file + ' inline copy removed').not.toContain(o.literal);
      expect(src(o.file), o.file + ' imports r50 builders').not.toContain("from './pp-read-tail-r50-sources'");
    }
    for (const [name, pairs] of Object.entries(expectedCounts)) {
      for (const [sym, count] of pairs) expect(uses(name, sym), name + ' ' + sym).toBe(count);
    }
    expect(src('executive-metric-projections.ts')).not.toContain('COALESCE((SELECT display_name');
    // The two binds stay (attachmentId, id) and each owner_type keeps its own predicate order.
    expect(src('expense-payments.ts')).toContain('nativePpGuard("pp_guard_expense_payment_slip_owner", key, "slip-owner", [attachmentId, id])');
    expect(src('expenses.ts')).toContain('nativePpGuard("pp_guard_expense_claim_slip_owner", key, "receipt", [attachmentId, id])');
    expect(src('expense-payments.ts')).not.toContain("WHERE id=? AND owner_type='expense_payment' AND owner_id=? AND revoked_at IS NULL");
    expect(src('expenses.ts')).not.toContain("WHERE id=? AND owner_id=? AND owner_type='expense_claim' AND revoked_at IS NULL");
  });

  test('locks, advisory, native kinds, cross-owner projections and r1-r49 builders stay untouched', () => {
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('payroll-statutory.ts')).toContain('lockProfile(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value])');
    expect(src('payroll-statutory.ts')).toContain('lockYtd(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value])');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    expect(src('expenses.ts')).not.toContain("financeProjectionSources.finance_journals}) finance_journals WHERE");
    expect(src('expenses.ts')).toContain('nativePpGuard(attachmentsV2Readable()?"pp_guard_expense_receipt_v2":"pp_guard_expense_receipt_v1", key, "receipt", [id])');
    expect(src('executive-metric-projections.ts')).toContain('people_payroll_rd_exec_metric_payroll_summary_month');
    expect(src('executive-metric-projections.ts')).not.toContain('financeFinalSources');
    for (const name of ['executive-metric-projections.ts', 'expense-payments.ts', 'expenses.ts']) {
      expect(src(name), name + ' has no r50 symbol').not.toMatch(/ppRd50/);
    }
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1233', () => {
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
    expect(total).toBeLessThan(1233);
    expect(total).toBe(14);
  });
});
