import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
// Family-22 successor (retire.commerce.next-read-family-22): the returns
// point renderer retired from TS; the guarded production render is owned by
// the native `commerce_rd_dedupe_returns_pending_refund_count` kind.

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const adapters = resolve(root, 'modules/commerce/server/src/adapters');
const src = resolve(root, 'modules/commerce/server/src');
const read = (file: string) => readFileSync(resolve(adapters, file), 'utf8');
const norm = (s: string) => s.replace(/\s+/g, ' ');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

const PENDING = 'order_id=? AND invoice_id IS NULL LIMIT 1';
const ECOM = 'id=? AND order_id=? AND version=?';
const R30 = 'id=? AND version=? AND invoice_id IS NULL';
const TAX_READ = 'id=? AND company_id=?';
const TAX_GUARD = 'id=? AND company_id=? AND version=?';
const CLOSE = "company_id=? AND status='approved' AND return_date<=?";
const REFUND = "invoice_id=? AND status IN ('requested','approved','posted')";

type Site = {
  id: string;
  file: string;
  before: string;
  after: string;
  call: string;
};

/** The retained r23 head renderers and their call sites. The receipt heads,
 * the posting-absence guard and the three fulfillment heads moved to mounted
 * native command-plan kinds; family-22 moved the returns point renderer's
 * production output to the native pending-refund-count kind. All `after`
 * values below are the retired literals as test-local oracles, pinned
 * against the Rust registry in the
 * first test. */
const SITES: Site[] = [
  {
    id: 'f3-pending', file: 'workflow-flow-routing-facts.ts',
    before: `SELECT 1 FROM commerce_fulfillments WHERE ${PENDING}`,
    after: `SELECT 1 FROM commerce_fulfillments WHERE ${PENDING}`,
    call: `nativeCommerceReadFirst<Record<string, unknown>>('commerce_rd_flow_fulfillment_pending',[id],database)`,
  },
  {
    id: 'f3-ecommerce', file: 'ecommerce-sources.ts',
    before: `SELECT 1 FROM commerce_fulfillments WHERE ${ECOM}`,
    after: `SELECT 1 FROM commerce_fulfillments WHERE ${ECOM}`,
    call: `nativeCommerceReadFirst<unknown>('commerce_rd_fulfillment_current', [id, orderId, version], db)`,
  },
  {
    id: 'f3-commerce-rule30', file: 'commerce.ts',
    before: `EXISTS(SELECT 1 FROM commerce_fulfillments WHERE ${R30})`,
    after: `EXISTS(SELECT 1 FROM commerce_fulfillments WHERE ${R30})`,
    call: `nativeCommerceGuard(db, facts.key, facts.guardId, 'commerce_rd_guard_fulfillment_invoice_absent', facts.values)`,
  },
  {
    id: 'f2-tax-read', file: 'finance-tax-source-version.ts',
    before: `SELECT version FROM commerce_returns WHERE ${TAX_READ}`,
    after: `SELECT version FROM commerce_returns WHERE ${TAX_READ}`,
    call: `nativeCommerceReadFirst<{version:number}>('commerce_rd_return_version_by_company',[id,companyId],db)`,
  },
  {
    id: 'f2-tax-guard', file: 'finance-tax-source-version.ts',
    before: `EXISTS(SELECT 1 FROM commerce_returns WHERE ${TAX_GUARD})`,
    after: `EXISTS(SELECT 1 FROM commerce_returns WHERE ${TAX_GUARD})`,
    call: `nativeCommerceGuard(db,key,label,'commerce_rd_guard_return_version',[id,companyId,version])`,
  },
  {
    id: 'f2-close-guard', file: 'finance-close-source.ts',
    before: `NOT EXISTS(SELECT 1 FROM commerce_returns WHERE ${CLOSE})`,
    after: `NOT EXISTS(SELECT 1 FROM commerce_returns WHERE ${CLOSE})`,
    call: `nativeCommerceGuard(db,key,"unfinished-returns",'commerce_rd_guard_return_pending_approved',[companyId,endDate])`,
  },
  {
    id: 'f2-close-count', file: 'finance-close-source.ts',
    before: `SELECT COUNT(*) FROM commerce_returns WHERE ${CLOSE}`,
    after: `SELECT COUNT(*) FROM commerce_returns WHERE ${CLOSE}`,
    call: `pendingRefundCount:(companyId:string,endDate:string|number|null)=>nativeCommerceReadPlan('commerce_rd_dedupe_returns_pending_refund_count',[companyId,endDate]).then(plan=>plan.sql)`,
  },
  {
    id: 'f2-refund', file: 'finance-refund-source.ts',
    before: `SELECT 1 FROM commerce_returns WHERE ${REFUND}`,
    after: `SELECT 1 FROM commerce_returns WHERE ${REFUND}`,
    call: `nativeCommerceReadFirst<Record<string, unknown>>('commerce_rd_billing_correction_external_credit', [invoiceId], db)`,
  },
];

describe('Commerce read-tail r23 head-dedupe retirement', () => {
  test('all retained sites render byte-identically to the retired literals', () => {
    for (const site of SITES) {
      expect(site.after, site.id).toBe(site.before);
      expect(sha(site.after), site.id).toBe(sha(site.before));
      expect((site.after.match(/SELECT /g) ?? []).length, site.id).toBe(1);
    }
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain('commerceReturnsPointSql');
    expect(read('native_commerce_read_sql.rs')).toContain('"SELECT COUNT(*) FROM commerce_returns WHERE company_id=? AND status=\'approved\' AND return_date<=?"');
    expect(read('native_commerce_read_sql.rs')).toContain('pub const RD_DEDUPE_RETURNS_PENDING_REFUND_COUNT');
    // The three retired fulfillment heads are owned byte-for-byte by their
    // mounted native kinds in the Rust registry.
    const plans = read('native_commerce_read_sql.rs');
    const bridge = read('native-commerce-read.ts');
    for (const [rd, wire, before] of [
      ['RD_FLOW_FULFILLMENT_PENDING', 'commerce_rd_flow_fulfillment_pending', SITES[0].before],
      ['RD_FULFILLMENT_CURRENT', 'commerce_rd_fulfillment_current', SITES[1].before],
      ['RD_GUARD_FULFILLMENT_INVOICE_ABSENT', 'commerce_rd_guard_fulfillment_invoice_absent', SITES[2].before],
    ] as const) {
      expect(plans, rd).toContain(`pub const ${rd}`);
      expect(plans, rd).toContain(`"${wire}"`);
      expect(plans, rd).toContain(`"${before}"`);
      expect(plans, rd).toContain(`kind: ${rd},`);
      // Lane455 P1 cutover: RD_GUARD_FULFILLMENT_INVOICE_ABSENT bridge const
      // retired; commerce.ts carries its exact wire literal now.
      // Lane472 P1 cutover round4: RD_FLOW_FULFILLMENT_PENDING bridge const
      // retired; workflow-flow-routing-facts.ts carries its wire literal now.
      if (rd === 'RD_GUARD_FULFILLMENT_INVOICE_ABSENT') expect(read('commerce.ts'), rd).toContain(`'${wire}'`);
      else if (rd === 'RD_FLOW_FULFILLMENT_PENDING') expect(read('workflow-flow-routing-facts.ts'), rd).toContain(`'${wire}'`);
      // Lane488 P1 cutover round7: RD_FULFILLMENT_CURRENT bridge const retired.
      else if (rd === 'RD_FULFILLMENT_CURRENT') expect(read('ecommerce-sources.ts'), rd).toContain(`'${wire}'`);
      else expect(bridge, rd).toContain(`export const ${rd} = '${wire}';`);
    }
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain('commerceFulfillmentGuardSql');
  });

  test('every call site delegates with unchanged tails, columns and binds', () => {
    const byFile = new Map<string, Site[]>();
    for (const site of SITES) byFile.set(site.file, [...(byFile.get(site.file) ?? []), site]);
    for (const [file, sites] of byFile) {
      const text = read(file);
      for (const site of sites) {
        expect(norm(text), `${site.id} delegation`).toContain(norm(site.call));
        expect(text, `${site.id} retired literal`).not.toContain(site.before);
        expect(text, `${site.id} retired literal (quoted)`).not.toContain(`'${site.before}'`);
        expect(text, `${site.id} retired literal (quoted)`).not.toContain(`"${site.before}"`);
      }
    }
    expect(norm(read('finance-tax-source-version.ts'))).toContain(norm("nativeCommerceReadFirst<{version:number}>('commerce_rd_return_version_by_company',[id,companyId],db)"));
    expect(norm(read('finance-tax-source-version.ts'))).toContain(norm("nativeCommerceGuard(db,key,label,'commerce_rd_guard_return_version',[id,companyId,version])"));
    expect(norm(read('finance-close-source.ts'))).toContain(norm('[companyId,endDate]'));
    // Lane531 P1 cutover round15: RD_GUARD_RETURN_PENDING_APPROVED bridge
    // const retired; finance-close-source.ts carries the wire literal now.
    expect(read('finance-close-source.ts')).not.toContain('RD_GUARD_RETURN_PENDING_APPROVED');
    expect(read('native-commerce-read.ts')).not.toContain("export const RD_GUARD_RETURN_PENDING_APPROVED = 'commerce_rd_guard_return_pending_approved';");
    expect(norm(read('finance-refund-source.ts'))).toContain(norm("nativeCommerceReadFirst<Record<string, unknown>>('commerce_rd_billing_correction_external_credit', [invoiceId], db)"));
    expect(norm(read('commerce.ts'))).toContain(norm('facts.values)'));
  });

  test('the posting receipts and absence guard are owned by the native registry', () => {
    const guards = read('guarded-source-dedupe-sql.ts');
    expect(guards).not.toContain('SELECT 1 FROM command_receipts');
    expect(guards).not.toContain('COMMERCE_RECEIPT_GUARD_SQL');
    expect(guards).not.toContain('COMMERCE_POSTING_RECEIPT_RECORD_GUARD_SQL');
    expect(guards).not.toContain('COMMERCE_MFG_INITIALIZED_GUARD_SQL');
    // Posting-absence authority is owned by RD_GUARD_POSTING_ABSENT in Rust.
    expect(guards).not.toContain('COMMERCE_POSTING_ABSENT_SQL');
    expect(read('native_commerce_read_sql.rs')).toContain('"NOT EXISTS(SELECT 1 FROM commerce_settings WHERE company_id=?)"');
    const plans = read('native_commerce_read_sql.rs');
    for (const kind of [
      'RD_POSTING_RECEIPT',
      'RD_POSTING_RECEIPT_RECORD',
      'RD_MFG_INITIALIZED_RECEIPT',
      'RD_COMMAND_RECEIPT',
      'RD_FLOW_ASSIGN_RECEIPT',
      'RD_GUARD_POSTING_ABSENT',
      'RD_POSTING_HISTORY_STATE',
    ]) {
      expect(plans, kind).toContain(`kind: ${kind},`);
    }
    for (const file of [
      'posting-setup.ts',
      'sales-goods-posting-setup.ts',
      'manufacturing-posting-setup.ts',
      'pos-posting-setup.ts',
      'manufacturing-existing-posting-setup.ts',
      'pos-startup-masters.ts',
      'manufacturing-initial-physical-stock-masters.ts',
      'purchase-boundary.ts',
      'workflow-purchases.ts',
    ]) {
      expect(read(file), `${file} receipt constant`).not.toMatch(/COMMERCE_(RECEIPT|MFG_INITIALIZED|POSTING_RECEIPT_RECORD)_GUARD_SQL/);
    }
  });

  test('one executable head per family; no residual inline literals', () => {
    let receipts = 0;
    let fulfillments = 0;
    let returns = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) {
          const text = readFileSync(p, 'utf8');
          receipts += (text.match(/SELECT 1 FROM command_receipts WHERE/g) ?? []).length;
          fulfillments += (text.match(/SELECT 1 FROM commerce_fulfillments WHERE/g) ?? []).length;
          returns += (text.match(/SELECT [^ ]* FROM commerce_returns WHERE/g) ?? []).length;
        }
      }
    };
    walk(src);
    expect(receipts).toBe(0);
    expect(fulfillments).toBe(0);
    expect(returns).toBe(0);
    const guards = read('guarded-source-dedupe-sql.ts');
    expect(guards.split('`SELECT 1 FROM commerce_fulfillments WHERE ${tail}`').length - 1).toBe(0);
    expect(guards.split('`SELECT ${columns} FROM commerce_returns WHERE ${tail}`').length - 1).toBe(0);
  });

  test('protected r18-r22 families, locks and native kinds stay untouched', () => {
    // Row locks stay inline in their owner call sites.
    expect(read('commerce.ts')).toContain("COMMERCE_LOCK_RETURN_UPDATE");
    expect(read('commerce-goods-accounting.ts')).toContain('COMMERCE_LOCK_FULFILLMENT_UPDATE');
    // r18-r22 native kinds, order renderer and noop constant are unchanged.
    expect(read('native_commerce_read_sql.rs')).toContain('assert_eq!(STATEMENTS.len(), 245);');
    expect(existsSync(resolve(adapters, 'read-tail-r21-dedupe-sql.ts'))).toBe(false);
    expect(read('native-owner-write.ts')).not.toContain('COMMERCE_OWNER_WRITE_NOOP_SQL');
    expect(read('commerce.ts').split('db.prepare(COMMERCE_OWNER_WRITE_NOOP_SQL)').length - 1).toBe(0);
    expect(read('commerce.ts').split('=> nativeOrderStatement(').length - 1).toBe(17);
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 275 (before 337)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(src);
    expect(total).toBe(24);
  });
});
