import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;
const binds = (s: string) => (s.match(/\?/g) ?? []).length;
const selects = (s: string) => (s.match(/SELECT /g) ?? []).length;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-r41 oracles recorded from `pos.ts` at BEFORE=175
// (git blob 2509c7ea8b09cccc91721a883d985dc77492fdcd). Byte-identity oracles
// only, never live query sources. The folded head is the refund-payment scalar
// subquery used twice inside `readPosRefundPayments3`: once for the
// `refunded_minor` column and once inside `contribution_minor`. It is
// byte-identical at both sites (213 bytes, 1 SELECT, zero binds, no row lock)
// and reads only POS-owned tables (pos_refund_payments / pos_refunds). The
// zero-arg owner-local renderer returns the exact literal, so the fully
// rendered payment statement keeps its 3 SELECTs, 7 binds and original byte
// sequence. This is a new family beyond r35-r40: r40 folded the differently
// indented `::numeric`-less variant in executive-evidence-sources.ts, not this
// `::text` variant in pos.ts. No r35-r40 native/lock/renderer head, sale-child
// or owner_writes registry, advisory lock, PMS fragment, day-report/Stripe
// registry, settlement mirror or cross-owner projection is touched.
const HEAD = `SELECT sum(rp.amount_minor)::numeric FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
       WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)`;
const HEAD_SHA = '62e967ba3f57343cfef8792e7481151512e24c32645c50f0490e5aeb0b346d75';
const RENDERED_FULL = `SELECT p.id source_id,'payment' source_type,s.id sale_id,s.number receipt_number,
     s.business_date,NULL::text accounting_date,s.currency,s.state sale_state,p.state,p.method,p.amount_minor::text amount_minor,
     COALESCE((SELECT sum(rp.amount_minor)::numeric FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
       WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0)::text refunded_minor,
     (p.amount_minor::numeric-COALESCE((SELECT sum(rp.amount_minor)::numeric FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id AND r.company_id=p.company_id
       WHERE rp.payment_id=p.id AND rp.state='succeeded' AND r.kind='sale'),0))::text contribution_minor,
     p.version revision,s.version sale_version,s.branch_id,p.created_at
   FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id AND s.company_id=p.company_id
   WHERE p.id=? AND p.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.currency=?
     AND s.business_date BETWEEN ? AND ? AND s.state='completed' AND p.state='succeeded' LIMIT 1`;
const RENDERED_FULL_SHA = '5299bafa4da2d4476f7df990b4214281e0ca2152148c92a11f214b8c506636d5';
const RENDERER = 'const refundPaymentSumTextSql = (): string => `';
const CALL = '${refundPaymentSumTextSql()}';

describe('POS read-tail r41 refund-payment text subquery dedupe', () => {
  test('fold: byte-identical head is authored in the native owner (lane 25 wave 2)', () => {
    const rust = read('native_lane_25/postgres.rs');
    const pos = read('pos.ts');
    expect(sha(HEAD)).toBe(HEAD_SHA);
    expect(HEAD.length).toBe(213);
    expect(selects(HEAD)).toBe(1);
    expect(binds(HEAD)).toBe(0);
    expect(HEAD.startsWith('SELECT sum(rp.amount_minor)::numeric FROM pos_refund_payments rp')).toBe(true);
    expect(HEAD.endsWith("AND r.kind='sale'),0)")).toBe(true);
    expect(HEAD).not.toContain('FOR UPDATE');
    expect(HEAD.endsWith('\n')).toBe(false);
    expect(occurrences(rust, HEAD)).toBe(2);
    expect(pos).not.toContain(RENDERER);
    expect(pos).toContain('nativePosEvidenceDetail');
  });

  test('native owner renders the payment detail byte-identically with 3 SELECTs and 7 binds', () => {
    const rust = read('native_lane_25/postgres.rs');
    const pos = read('pos.ts');
    expect(rust).toContain(RENDERED_FULL);
    expect(sha(RENDERED_FULL)).toBe(RENDERED_FULL_SHA);
    expect(selects(RENDERED_FULL)).toBe(3);
    expect(binds(RENDERED_FULL)).toBe(7);
    expect(pos).not.toContain(CALL);
    expect(pos).toContain('nativePosEvidenceDetail');
  });

  test('protected r35-r40 renderers, registries, advisory locks, PMS fragments, settlement mirrors and lock tails stay untouched', () => {
    const core = read('pos-core.ts');
    expect(core).not.toContain('SELECT * FROM pos_sales WHERE id=? FOR UPDATE');
    expect(core).toContain('nativePosSaleByIdLockStatement');
    expect(core).not.toContain('const posFulfillmentByIdLockSql');
    expect(core).not.toContain('const posRegisterByIdLockSql');
    expect((core.match(/FOR UPDATE/g) ?? []).length).toBe(0);
    expect(core).not.toContain('FOR UPDATE OF rp,r');
    expect(core).toContain("nativePosRun(db, facts.companyId, 'core_writecontext1_559', [facts.companyId])");
    expect(core).not.toContain('${pmsProjectionSources.pms_properties}');
    expect(core).toContain('nativePosPmsPropertyStatement(db, facts)');
    expect(read('pos.ts')).not.toContain('${pmsProjectionSources.pms_sources}');
    expect(read('pos.ts')).toContain('nativePosPmsSourceReversalStatement(db, facts)');
    expect(read('executive-evidence-sources.ts')).toContain('nativePosEvidenceRows');
    expect(read('executive-evidence-sources.ts')).not.toMatch(/\bSELECT\b/);
    expect(read('native_lane_25/postgres.rs')).toContain('LEG_POS_SALES');
    expect(read('pos.ts')).not.toContain('const allocatedTotalsHeadSql = (): string => `WITH allocated AS (');
    expect(read('pos.ts')).toContain('nativePosAllocatedGroupsStatement(db, facts)');
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    expect(read('pos-stripe.ts')).not.toContain('SELECT * FROM pos_sales WHERE id=? AND company_id=? FOR UPDATE');
    expect(read('owner_writes.rs')).toContain('assert_eq!(KINDS.len(), 278)');
    expect(read('owner_writes.rs')).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    expect(read('addon-package-obligations.ts')).not.toContain('SELECT ');
    expect(read('owner-projection-fragments.json')).not.toContain('addonHotel'); // Fam10: hotel settlement keys retired
  });

  test('retirement:ts-statements decreased 175 -> 173 (r42 continues below the r41 BEFORE=175 baseline)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(2);
    expect(total).toBeLessThan(175);
  });
});
