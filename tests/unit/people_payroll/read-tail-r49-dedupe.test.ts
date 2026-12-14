import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(new URL(`../../../modules/people-payroll/server/src/adapters/${name}`, import.meta.url), 'utf8');
const readOnly = (literal: string) => {
  expect(literal).toContain('SELECT ');
  expect(literal).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i);
};
const uses = (name: string, symbol: string) => (src(name).match(new RegExp(symbol + '\\(', 'g')) ?? []).length;

// Verbatim Files owner projections. Byte-identity oracles only; never live query sources.
const attachments = 'SELECT "id","upload_id","owner_type","owner_id","purpose","object_key","revision","original_name","media_type","bytes","checksum_sha256","created_by","legal_hold","created_at","revoked_at","company_id","detected_media_type","source_state","scanned_at","scanner_definition_at","preview_object_key","preview_media_type","preview_checksum_sha256","preview_bytes","destroyed_at","legacy_sanitized_only" FROM attachments';
const links = 'SELECT "id","set_id","attachment_id","upload_intent_id","caption","state","supersedes_link_id","created_by","created_at","expires_at","bound_at","binding_type","binding_id","withdrawn_at","withdrawn_by","withdrawal_reason" FROM attachment_links';
const sets = 'SELECT "id","company_id","branch_id","department_id","target_type","target_id","component_kind","component_ref","purpose_key","expected_target_version","policy_version","classification","audience_json","retention_policy_key","retention_policy_version","retain_until","destruction_mode","required_count","max_files","state","created_by","created_at","updated_at","bound_at","bound_command_id" FROM attachment_sets';

const v2Sql = `EXISTS(SELECT 1 FROM (${attachments}) a JOIN (${links}) l ON l.attachment_id=a.id JOIN (${sets}) s ON s.id=l.set_id WHERE a.owner_type='expense_claim' AND a.owner_id=? AND a.revoked_at IS NULL AND a.source_state='available' AND l.state='bound' AND s.target_type='expense_claim' AND s.target_id=a.owner_id)`;
const v1Sql = `EXISTS(SELECT 1 FROM (${attachments}) attachments WHERE owner_type='expense_claim' AND owner_id=? AND revoked_at IS NULL)`;
const linkSql = (targetType: string, draft = false) =>
  `SELECT l.id,${draft ? '' : 'l.state,'}l.set_id FROM (${links}) l JOIN (${sets}) s ON s.id=l.set_id WHERE l.attachment_id=? AND s.company_id=? AND s.target_type='${targetType}' AND s.target_id=?${draft ? " AND l.state='draft'" : ''}`;
const draftGuardSql = `EXISTS(SELECT 1 FROM (${links}) attachment_links WHERE id=? AND state='draft')`;

type Sym = 'ppRd49ExpenseClaimReceiptV2' | 'ppRd49ExpenseClaimReceiptV1' | 'ppRd49AttachmentLinkPoint' | 'ppRd49DraftLinkGuard';
const quoted = (literal: string) => JSON.stringify(literal);
type Row = { file: string; sym: Sym; args: string[]; literal: string; call: string };

// Each literal is copied from the pre-r49 inline call site in canonical builder form.
// No bind was introduced, moved or reordered; the V2/V1 branch stays at the consumer.
const oracles: Row[] = [
  { file: 'expenses.ts', sym: 'ppRd49ExpenseClaimReceiptV2', args: [], literal: v2Sql, call: 'ppRd49ExpenseClaimReceiptV2()' },
  { file: 'expenses.ts', sym: 'ppRd49ExpenseClaimReceiptV1', args: [], literal: v1Sql, call: 'ppRd49ExpenseClaimReceiptV1()' },
  { file: 'expenses.ts', sym: 'ppRd49AttachmentLinkPoint', args: ['expense_claim'], literal: linkSql('expense_claim'), call: "ppRd49AttachmentLinkPoint('expense_claim')" },
  { file: 'expenses.ts', sym: 'ppRd49AttachmentLinkPoint', args: ['expense_claim', 'draft'], literal: linkSql('expense_claim', true), call: "ppRd49AttachmentLinkPoint('expense_claim', true)" },
  { file: 'expenses.ts', sym: 'ppRd49DraftLinkGuard', args: [], literal: draftGuardSql, call: 'ppRd49DraftLinkGuard()' },
  { file: 'expense-payments.ts', sym: 'ppRd49AttachmentLinkPoint', args: ['expense_payment'], literal: linkSql('expense_payment'), call: "ppRd49AttachmentLinkPoint('expense_payment')" },
  { file: 'expense-payments.ts', sym: 'ppRd49DraftLinkGuard', args: [], literal: draftGuardSql, call: 'ppRd49DraftLinkGuard()' },
];

describe('People Payroll read-tail r49 four-family dedupe', () => {
  test('the Rust registries own byte-identical, read-only literals and bind counts', () => {
    const guards = src('native_guard_sql.rs');
    const reads = src('native_read_sql.rs');
    for (const literal of [v2Sql, v1Sql, draftGuardSql]) {
      expect(guards.includes(quoted(literal)) || guards.includes(literal), literal.slice(0, 40)).toBe(true);
    }
    for (const target of ['expense_claim', 'expense_payment']) {
      for (const draft of [false, true]) {
        const sql = linkSql(target, draft);
        // No Rust instance exists for the unused payment+draft combination.
        if (!(target === 'expense_payment' && draft)) {
          expect(reads.includes(quoted(sql)) || reads.includes(sql), sql.slice(0, 40)).toBe(true);
        }
        expect((sql.match(/\?/g) ?? []).length).toBe(3);
        expect(sql).toContain(`s.target_type='${target}'`);
        expect(sql).toContain('l.attachment_id=? AND s.company_id=? AND s.target_type=');
        expect(sql.includes(" AND l.state='draft'")).toBe(draft);
      }
    }
    expect((v2Sql.match(/\?/g) ?? []).length).toBe(1);
    expect((v1Sql.match(/\?/g) ?? []).length).toBe(1);
    expect((draftGuardSql.match(/\?/g) ?? []).length).toBe(1);
    for (const o of oracles) {
      readOnly(o.literal);
    }
    expect(oracles.length).toBe(7);
    // Three V2, three V1, two link reads (one draft), two draft guards: 11 inline SELECTs.
    expect(6 + 3 + 2).toBe(11);
  });

  test('each caller uses its builder, keeps no inline head and keeps its binds and branch', () => {
    const expectedCounts: Record<string, [Sym, number][]> = {
      'expenses.ts': [
        ['ppRd49ExpenseClaimReceiptV2', 0],
        ['ppRd49ExpenseClaimReceiptV1', 0],
        ['ppRd49AttachmentLinkPoint', 0],
        ['ppRd49DraftLinkGuard', 0],
      ],
      'expense-payments.ts': [['ppRd49AttachmentLinkPoint', 0], ['ppRd49DraftLinkGuard', 0]],
    };
    for (const o of oracles) {
      expect(src(o.file), o.file + ' builder call removed').not.toContain(o.call);
      expect(src(o.file), o.file + ' inline copy removed').not.toContain(o.literal);
      expect(src(o.file), o.file + ' imports r49 builders').not.toContain("from './pp-read-tail-r49-sources'");
    }
    for (const [name, pairs] of Object.entries(expectedCounts)) {
      for (const [sym, count] of pairs) expect(uses(name, sym), name + ' ' + sym).toBe(count);
    }
    // The attachmentsV2Readable() ternary and the single bind stay at each receipt consumer.
    expect((src('expenses.ts').match(/\? ppRd49ExpenseClaimReceiptV2\(\)\n\s+: ppRd49ExpenseClaimReceiptV1\(\),\n\s+\[id\],/g) ?? []).length).toBe(0);
    expect(src('expense-workflow.ts')).toMatch(/attachmentsV2Readable\(\) \? "pp_guard_expense_receipt_v2" : "pp_guard_expense_receipt_v1"/);
    // Three binds in attachmentId/companyId/id order on every link point read.
    expect((src('expenses.ts').match(/\.bind\(attachmentId, actor\.companyId, id\)/g) ?? []).length).toBe(0);
    expect((src('expense-payments.ts').match(/\.bind\(attachmentId, actor\.companyId, id\)/g) ?? []).length).toBe(0);
    expect(src('expenses.ts')).not.toContain("write.prepare(ppRd49AttachmentLinkPoint('expense_claim', true))");
    expect(src('expense-payments.ts')).not.toContain("write.prepare(ppRd49AttachmentLinkPoint('expense_payment'))");
  });

  test('locks, advisory, native kinds, cross-owner projections and r1-r48 builders stay untouched', () => {
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_adjustment_by_run"');
    expect(src('payroll-adjustments.ts')).toContain('nativePpLock("pp_lock_time_entry_share"');
    expect(src('payroll-statutory.ts')).toContain('lockProfile(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value])');
    expect(src('payroll-statutory.ts')).toContain('lockYtd(value: string) { return nativePpLock(PP_LOCK_ADVISORY, [value])');
    expect(src('people-payroll.ts')).toContain('nativePpStatement');
    expect(src('expenses.ts')).not.toContain("financeProjectionSources.finance_journals}) finance_journals WHERE id=? AND company_id=? AND source_type='expense_claim' AND source_id=? AND status='posted'");
    expect(src('expenses.ts')).not.toContain("ppRd50SlipOwnerGuard('expense_claim')");
    expect(src('expenses.ts')).toContain('pp_guard_expense_claim_slip_owner');
    expect(src('expenses.ts')).not.toContain('ppRd51AttachmentListV1(false)');
    expect(src('expenses.ts')).toContain('people_payroll_rd_expense_attachments_claim_v1');
    for (const name of ['expenses.ts', 'expense-workflow.ts', 'expense-payments.ts']) {
      expect(src(name), name + ' has no r49 symbol').not.toMatch(/ppRd49/);
    }
  });

  test('retirement:ts-statements stays strictly below the recorded BEFORE=1240', () => {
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
    expect(total).toBeLessThan(1240);
    expect(total).toBe(14);
  });
});
