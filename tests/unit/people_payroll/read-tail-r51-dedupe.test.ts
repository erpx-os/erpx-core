import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;
const flat = (text: string) => text.replace(/\s+/g, ' ');

// Verbatim Files / Finance / Commerce owner projections. Byte-identity oracles only; never live query sources.
const attachments = 'SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments';
const links = 'SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links';
const sets = 'SELECT "id","company_id","branch_id","department_id","target_type","target_id","component_kind","component_ref","purpose_key","expected_target_version","policy_version","classification","audience_json","retention_policy_key","retention_policy_version","retain_until","destruction_mode","required_count","max_files","state","created_by","created_at","updated_at","bound_at","bound_command_id" FROM attachment_sets';
const financeAccounts = 'SELECT "id","chart_id","company_id","code","name","category","parent_id","currency","is_control","status","version","created_at","updated_at","control_kind" FROM finance_accounts';
const commerceSettings = 'SELECT "company_id","chart_id","currency","receivable_account_id","payable_account_id","revenue_account_id","inventory_account_id","clearing_account_id","cogs_account_id","input_tax_account_id","output_tax_account_id","cash_account_id" FROM commerce_settings';

// Each literal is copied from the pre-r51 inline call site in canonical builder form.
// The four divergences are exactly: owner_id column, expense_payment_drafts join,
// l.state bound / draft-or-bound and ORDER BY created_at / a.created_at.
const claimV2Sql = `SELECT DISTINCT a.id,a.original_name,a.media_type,a.bytes FROM (${attachments}) a
             JOIN (${links}) l ON l.attachment_id=a.id JOIN (${sets}) s ON s.id=l.set_id
             WHERE a.owner_type='expense_claim' AND a.owner_id=? AND a.revoked_at IS NULL
               AND a.source_state='available' AND l.state='bound'
               AND s.target_type='expense_claim' AND s.target_id=a.owner_id ORDER BY a.id`;
const claimV1Sql = `SELECT id,original_name,media_type,bytes FROM (${attachments}) attachments WHERE owner_type='expense_claim' AND owner_id=? AND revoked_at IS NULL ORDER BY created_at`;
const paymentV2Sql = (readOnlyState: boolean) => `SELECT DISTINCT a.id,a.owner_id,a.original_name,a.media_type,a.bytes FROM (${attachments}) a
             JOIN expense_payment_drafts d ON d.id=a.owner_id
             JOIN (${links}) l ON l.attachment_id=a.id JOIN (${sets}) s ON s.id=l.set_id
             WHERE a.owner_type='expense_payment' AND d.expense_id=? AND d.company_id=? AND a.revoked_at IS NULL
               AND a.source_state='available' AND l.state${readOnlyState ? "='bound'" : " IN ('draft','bound')"}
               AND s.target_type='expense_payment' AND s.target_id=a.owner_id ORDER BY a.id`;
const paymentV1Sql = `SELECT a.id,a.owner_id,a.original_name,a.media_type,a.bytes FROM (${attachments}) a JOIN expense_payment_drafts d ON d.id=a.owner_id WHERE a.owner_type='expense_payment' AND d.expense_id=? AND d.company_id=? AND a.revoked_at IS NULL ORDER BY a.created_at`;
const guardSql = (categoryFirst: boolean, tail: string) =>
  `EXISTS(SELECT 1 FROM (${financeAccounts}) a JOIN (${commerceSettings}) s ON s.chart_id=a.chart_id AND s.company_id=a.company_id WHERE a.id=? AND a.company_id=? AND ${categoryFirst ? "a.category='expense' AND a.status='active'" : "a.status='active' AND a.category='expense'"} AND ${tail})`;

type Sym = 'ppRd51AttachmentListV2' | 'ppRd51AttachmentListV1' | 'ppRd51AccountingCategoryGuard';
type Row = { file: string; sym: Sym; args: string[]; literal: string; binds: string[]; call: string; bindCall: string };
const quoted = (literal: string) => JSON.stringify(literal);

// One row per former inline site. Binds are the original arrays, in original order.
const oracles: Row[] = [
  {
    file: 'expenses.ts', sym: 'ppRd51AttachmentListV2', args: ['claim', 'readOnly'], literal: claimV2Sql,
    binds: ['id'], call: 'ppRd51AttachmentListV2(false, true)', bindCall: '.bind(id)',
  },
  {
    file: 'expenses.ts', sym: 'ppRd51AttachmentListV1', args: ['claim'], literal: claimV1Sql,
    binds: ['id'], call: 'ppRd51AttachmentListV1(false)', bindCall: '.bind(id)',
  },
  {
    file: 'expenses.ts', sym: 'ppRd51AttachmentListV2', args: ['payment', 'draftOrBound'], literal: paymentV2Sql(false),
    binds: ['id', 'actor.companyId'], call: 'ppRd51AttachmentListV2(true, attachmentsV2ReadOnly())', bindCall: '.bind(id, actor.companyId)',
  },
  {
    file: 'expenses.ts', sym: 'ppRd51AttachmentListV2', args: ['payment', 'readOnly'], literal: paymentV2Sql(true),
    binds: ['id', 'actor.companyId'], call: 'ppRd51AttachmentListV2(true, attachmentsV2ReadOnly())', bindCall: '.bind(id, actor.companyId)',
  },
  {
    file: 'expenses.ts', sym: 'ppRd51AttachmentListV1', args: ['payment'], literal: paymentV1Sql,
    binds: ['id', 'actor.companyId'], call: 'ppRd51AttachmentListV1(true)', bindCall: '.bind(id, actor.companyId)',
  },
  {
    file: 'expense-drafts.ts', sym: 'ppRd51AccountingCategoryGuard', args: ['categoryFirst', 'nullable-both'],
    literal: guardSql(true, '(?::text IS NULL OR (a.currency=? AND s.currency=?))'),
    binds: ['category', 'actor.companyId', 'currency', 'currency', 'currency'],
    call: "ppRd51AccountingCategoryGuard(true, 'nullable-both')", bindCall: '[category, actor.companyId, currency, currency, currency]',
  },
];

describe('People Payroll read-tail r51 dedupe', () => {
  test('the Rust read and guard registries own byte-identical, read-only literals and bind counts', () => {
    const reads = src('native_read_sql.rs');
    const guards = src('native_guard_sql.rs');
    for (const o of oracles) {
      const registry = o.sym === 'ppRd51AccountingCategoryGuard' ? guards : reads;
      // Guard conditions are raw strings in Rust; list reads are escaped strings.
      expect(registry, o.file + ' ' + o.call).toContain(o.sym === 'ppRd51AccountingCategoryGuard' ? o.literal : quoted(o.literal));
      expect((o.literal.match(/\?/g) ?? []).length, o.file + ' bind arity').toBe(o.binds.length);
      readOnly(o.literal);
    }
    expect(oracles.length).toBe(6);
  });

  test('each caller uses its builder, keeps no inline copy and keeps binds and branch', () => {
    for (const o of oracles) {
      // All six oracle sites migrated to native read/guard plans; the r51
      // builders and their dead expenses.ts imports are retired.
      expect(src(o.file), o.file + ' builder call removed').not.toContain(o.call);
      expect(src(o.file), o.file + ' inline copy removed').not.toContain(o.literal);
    }
    expect(src('expenses.ts')).toContain('people_payroll_rd_expense_attachments_claim_v2');
    expect(src('expense-workflow.ts')).toContain('PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY');
    expect(uses('expenses.ts', 'ppRd51AttachmentListV2')).toBe(0);
    expect(uses('expenses.ts', 'ppRd51AttachmentListV1')).toBe(0);
    expect(uses('expense-drafts.ts', 'ppRd51AccountingCategoryGuard')).toBe(0);
    expect(src('expense-workflow.ts')).toContain('PP_GUARD_EXPENSE_ACCOUNTING_CATEGORY');
    // The attachmentsV2Readable() branch and the reads-only payment state branch stay at the consumer.
    expect(src('expenses.ts')).not.toContain('ppRd51AttachmentListV2(false, true)');
    expect(src('expenses.ts')).not.toContain('ppRd51AttachmentListV1(false)');
  });

  test('locks, advisory, native kinds, cross-owner projections and r1-r50 builders stay untouched', () => {
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-statutory.ts')).toContain('nativePpLock(PP_LOCK_ADVISORY');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    expect(src('expenses.ts')).not.toContain("financeProjectionSources.finance_journals}) finance_journals WHERE id=? AND company_id=? AND source_type='expense_claim' AND source_id=? AND status='posted'");
    expect(src('expenses.ts')).not.toContain("ppRd50SlipOwnerGuard('expense_claim')");
    expect(src('expenses.ts')).toContain('pp_guard_expense_claim_slip_owner');
    expect(src('expense-workflow.ts')).toContain('pp_guard_expense_open_period');
    for (const name of ['expenses.ts', 'expense-drafts.ts', 'expense-workflow.ts']) {
      expect(src(name), name + ' has no r51 symbol').not.toMatch(/ppRd51/);
    }
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1228', () => {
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
    expect(total).toBeLessThan(1228);
    expect(total).toBe(14);
  });
});
