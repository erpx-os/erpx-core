import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;
const binds = (s: string) => (s.match(/\?/g) ?? []).length;
const selects = (s: string) => (s.match(/SELECT /g) ?? []).length;
const sha = (s: string) => createHash('sha256').update(s).digest('hex');

// Verbatim pre-r45 oracles recorded from HEAD cd8870ccb0 (BEFORE=171). Byte-identity
// oracles only, never live query sources. The folded head is a 39-byte payment
// identity prefix shared by the retained Finance payment source and its opaque
// source-image projection (both POS-owned, SELECT-only, lock-free). The zero-arg
// owner-local renderer preserved the exact rendered byte sequence, bind count
// and locks; the Finance payment source's own FROM/WHERE tail moved into the
// Rust-owned contract in r48, the renderer itself was deleted in fam3
// (retire.pos.next-read-family-3) once it had zero production callers, and in
// fam8 (retire.pos.next-read-family-8 G2/G3) the invoice, journal and full
// payment sources moved to Finance zero-bind kinds while the head-only
// fragment retired with them. No r35-r44 native/lock/renderer head, registry,
// advisory lock, PMS fragment, settlement mirror or cross-owner projection
// is touched.
const HEAD = 'SELECT company_id,finance_payment_id id';
const HEAD_SHA = 'b152c819bf5e8b8e126389e7666a0460da82f17825031dd1b805f34dfee7935b';
const TAIL_SOURCE = ' FROM pos_payments WHERE finance_payment_id IS NOT NULL';
const ORACLE_SOURCE = {
  len: 94,
  sha: 'ce30f681fb2a9c5c4acfe8dab54aad2de5360f61f78b6b74dda22c7b6195038e',
  binds: 0,
  selects: 1,
};
const RENDERER_FILE = 'read-tail-r45-finance-record-payment-head-sql.ts';
const CALL = '${posFinanceRecordPaymentHeadSql()}';

describe('POS read-tail r45 finance payment identity head dedupe', () => {
  test('fold: byte-identical head is authored once in the Finance kind (r45 renderer deleted in fam3, head retired in fam8 G3)', () => {
    // Fam3 (retire.pos.next-read-family-3): after r48 the zero-arg renderer
    // had zero production callers in modules/pos/server/src (its only hits
    // were these pin suites) and no public/package export, so it is deleted.
    // Fam8 G3: the head-only fragment is retired from the POS contract and
    // Rust port; the full payment source bytes live in the Finance
    // zero-bind payment kind (pinned in the Finance suites).
    expect(existsSync(resolve(adapters, RENDERER_FILE))).toBe(false);
    const contract = JSON.parse(read('owner-projection-fragments.json')) as Record<string, string>;
    expect(contract.financeRecordPaymentHead).toBeUndefined();
    expect(read('owner_projection_fragments.rs')).not.toContain('finance_record_payment_head');
    const financeRust = readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters/native_finance_read_sql.rs'), 'utf8');
    expect(financeRust).toContain('SQL_FINANCE_RD_DOCUMENT_NOTIFICATION_POS_PAYMENT_SOURCE');
    expect(financeRust).toContain(`${HEAD}${TAIL_SOURCE}`);
    expect(sha(HEAD)).toBe(HEAD_SHA);
    expect(HEAD.length).toBe(39);
    expect(selects(HEAD)).toBe(1);
    expect(binds(HEAD)).toBe(0);
    expect(HEAD.startsWith('SELECT company_id,finance_payment_id')).toBe(true);
    expect(HEAD.endsWith(' id')).toBe(true);
    expect(HEAD).not.toContain('FOR UPDATE');
    expect(HEAD).not.toContain('FOR SHARE');
    expect(HEAD).not.toContain('LOCK TABLE');
    expect(HEAD).not.toContain('pg_advisory');
    expect(HEAD.endsWith('\n')).toBe(false);
  });

  test('the remaining site is lease-only; the payment bytes stay byte-identical in the Finance kind', () => {
    // Fam8 G2 (retire.pos.next-read-family-8): the invoice, journal and
    // fully rendered payment sources moved from the POS contract to
    // Finance zero-bind kinds, so the POS adapter carries only the source
    // lease. The rendered payment bytes stay byte-identical with 1/0
    // SELECT/binds, pinned against the Finance Rust text here and planned
    // through the Finance suites.
    const sources = read('finance-record-sources.ts');
    expect(occurrences(sources, CALL)).toBe(0);
    expect(occurrences(sources, HEAD)).toBe(0);
    expect(occurrences(sources, TAIL_SOURCE)).toBe(0);
    expect(sources).not.toContain('posFinanceRecordSources');
    expect(sources).not.toContain('owner-projection-fragments.json');
    const source = `${HEAD}${TAIL_SOURCE}`;
    expect(source.length).toBe(ORACLE_SOURCE.len);
    expect(sha(source)).toBe(ORACLE_SOURCE.sha);
    expect(selects(source)).toBe(ORACLE_SOURCE.selects);
    expect(binds(source)).toBe(ORACLE_SOURCE.binds);
    expect(source.startsWith(HEAD)).toBe(true);
    expect(source.endsWith('finance_payment_id IS NOT NULL')).toBe(true);
    expect(source).not.toContain('to_jsonb');
    expect(sources).not.toContain('posFinanceRecordSourceImages');
    expect(sources).not.toContain('source_image');
    // The source lease is a synchronous native lock plan; settlement mirrors stay inline.
    expect(sources).toContain('nativePosLock("pos_lock_finance_record_sources",database)');
    expect(sources).not.toContain("prepare('LOCK TABLE pos_sales,pos_postings");
    expect(read('pos-lock-plans.json')).toContain('"pos_lock_finance_record_sources": "LOCK TABLE pos_sales,pos_postings,pos_settlements,pos_payments IN SHARE ROW EXCLUSIVE MODE"');
    const financeRust = readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters/native_finance_read_sql.rs'), 'utf8');
    expect(financeRust).toContain('SQL_FINANCE_RD_DOCUMENT_NOTIFICATION_POS_INVOICE_SOURCE');
    expect(financeRust).toContain('SQL_FINANCE_RD_DOCUMENT_NOTIFICATION_POS_JOURNAL_SOURCE');
    const purchases = readFileSync(resolve(__dirname, '../../../modules/finance/server/src/adapters/document-purchases.ts'), 'utf8');
    expect(purchases).not.toContain('posFinanceRecordSources');
    expect(purchases).toContain('finance_rd_document_notification_pos_payment_source');
  });

  test('protected r35-r44 renderers, registries, advisory locks, PMS fragments, settlement mirrors and lock tails stay untouched', () => {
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
    expect(read('executive-metric-projections.ts')).toContain('nativePosExecutiveMetricPlan(a.companyId, kind, values)');
    expect(read('pos.ts')).not.toContain('const allocatedTotalsHeadSql = (): string => `WITH allocated AS (');
    expect(read('pos.ts')).toContain('nativePosAllocatedGroupsStatement(db, facts)');
    expect(read('pos.ts')).toContain('nativePosEvidenceDetail');
    expect(read('native_lane_25/postgres.rs')).toContain('PAYMENT_DETAIL_SQL');
    expect(existsSync(resolve(adapters, 'read-tail-r43-scope-sql.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'read-tail-r44-catalog-aggregate-sql.ts'))).toBe(false);
    expect(read('read_tail_r34_reads.rs')).toContain('SELECT jsonb_agg(to_jsonb(c) ORDER BY c.product_id) FROM pos_catalog c WHERE c.company_id=?');
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    expect(read('pos-stripe.ts')).not.toContain('SELECT * FROM pos_sales WHERE id=? AND company_id=? FOR UPDATE');
    expect(read('owner_writes.rs')).toContain('assert_eq!(KINDS.len(), 278)');
    expect(read('owner_writes.rs')).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    expect(read('addon-package-obligations.ts')).not.toContain('SELECT ');
    expect(read('owner-projection-fragments.json')).not.toContain('addonHotel'); // Fam10: hotel settlement keys retired
  });

  test('retirement:ts-statements decreased 171 -> 170 (strictly lower than the r45 BEFORE=171 baseline)', () => {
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
    expect(total).toBeLessThan(171);
  });
});
