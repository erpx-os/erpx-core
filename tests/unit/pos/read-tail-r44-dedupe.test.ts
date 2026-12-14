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

// Verbatim pre-r44 oracle recorded from HEAD a348ca7b1 (BEFORE=172). Byte-identity
// oracle only, never a live query source. The 79-byte catalog aggregate head was
// shared by the commerce attachment image read and the POS startup source read.
// r34 rendered the POS startup source state with the same head into the native
// owner registry; the commerce image read keeps its own byte-identical registry
// statement. No r35-r43 native/lock renderer, sale-child/owner_writes registry,
// advisory lock, PMS fragment, settlement mirror or cross-owner projection is
// touched.
const HEAD = 'SELECT jsonb_agg(to_jsonb(c) ORDER BY c.product_id) FROM pos_catalog c WHERE c.';
const HEAD_SHA = '348f981dcb7937af405d7e411df493b05b3c164ab433c06856c892f28e44b668';
const ORACLE_STARTUP = {
  len: 1212,
  sha: '8f26ad65557ce229cf39d490daad8552aa9d8c515772440fe71debb3526c72cf',
  binds: 13,
  selects: 13,
};
const STARTUP_SQL = `SELECT
 EXISTS(SELECT 1 FROM pos_settings WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_sales WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_shifts WHERE company_id=?) OR EXISTS(SELECT 1 FROM pos_postings WHERE company_id=?) economics,
 jsonb_build_object('settings',(SELECT to_jsonb(s) FROM pos_settings s WHERE s.company_id=?),'registers',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM pos_registers r WHERE r.company_id=?),'catalog',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.product_id) FROM pos_catalog c WHERE c.company_id=?),'registerCatalog',(SELECT jsonb_agg(to_jsonb(c) ORDER BY c.register_id,c.product_id) FROM pos_register_catalog c JOIN pos_registers r ON r.id=c.register_id WHERE r.company_id=?),'sales',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM pos_sales s WHERE s.company_id=?),'shifts',(SELECT jsonb_agg(to_jsonb(s) ORDER BY s.id) FROM pos_shifts s WHERE s.company_id=?),'payments',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM pos_payments p WHERE p.company_id=?),'refunds',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM pos_refunds r WHERE r.company_id=?),'postings',(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.source_key) FROM pos_postings p WHERE p.company_id=?))::text image`;

describe('POS read-tail r44 catalog aggregate head dedupe', () => {
  test('the shared head now lives only in the native owner registry', () => {
    expect(existsSync(resolve(adapters, 'read-tail-r44-catalog-aggregate-sql.ts'))).toBe(false);
    const registry = read('read_tail_r34_reads.rs');
    expect(occurrences(registry, HEAD)).toBe(2);
    expect(sha(HEAD)).toBe(HEAD_SHA);
    expect(HEAD.length).toBe(79);
    expect(selects(HEAD)).toBe(1);
    expect(binds(HEAD)).toBe(0);
    expect(HEAD.startsWith('SELECT jsonb_agg(to_jsonb(c) ORDER BY c.product_id)')).toBe(true);
    expect(HEAD.endsWith(' FROM pos_catalog c WHERE c.')).toBe(true);
    expect(HEAD).not.toContain('FOR UPDATE');
    expect(HEAD).not.toContain('FOR SHARE');
    expect(HEAD.endsWith('\n')).toBe(false);
  });

  test('startup delegates to the r34 native source-state kind; Commerce keeps its owner registry statement', () => {
    const commerce = read('commerce-attachment-sources.ts');
    const startup = read('startup-sources.ts');
    expect(occurrences(commerce, HEAD)).toBe(0);
    expect(occurrences(startup, HEAD)).toBe(0);
    expect(commerce).toContain('nativePosCommerceAttachmentImageStatement<{image:string}>');
    const renderedCommerce = `SELECT jsonb_build_object('catalog',(${HEAD}product_id=? AND c.company_id=?),'registers',(SELECT jsonb_agg(jsonb_build_object('selection',to_jsonb(s),'register',to_jsonb(r)) ORDER BY s.register_id) FROM pos_register_catalog s JOIN pos_registers r ON r.id=s.register_id AND r.company_id=? WHERE s.product_id=?))::text image`;
    const registry = read('core_keyed_reads.rs');
    expect(registry).toContain(`"${renderedCommerce}"`);
    expect(occurrences(read('read_tail_r34_reads.rs'), STARTUP_SQL.replaceAll('\n', '\\n'))).toBe(2);
    expect(STARTUP_SQL.length).toBe(ORACLE_STARTUP.len);
    expect(sha(STARTUP_SQL)).toBe(ORACLE_STARTUP.sha);
    expect(selects(STARTUP_SQL)).toBe(ORACLE_STARTUP.selects);
    expect(binds(STARTUP_SQL)).toBe(ORACLE_STARTUP.binds);
    expect(startup).toContain('nativePosStartupSourceStateStatement');
    expect(startup).toContain("nativePosLockContract('pos_lock_startup_sources',database)");
    expect(startup).not.toContain('LOCK TABLE');
    expect(read('native-pos-lock.ts')).not.toContain('pos_lock_startup_sources');
    expect(read('native-pos-core-statement.ts')).toContain('productId, company, company, productId');
    expect(read('native-pos-core-statement.ts')).toContain('Array.from({ length: 13 }, () => company)');
  });

  test('protected r35-r43 renderers, registries, advisory locks, PMS fragments, settlement mirrors and lock tails stay untouched', () => {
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
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    expect(read('owner_writes.rs')).toContain('assert_eq!(KINDS.len(), 278)');
    expect(read('owner_writes.rs')).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    expect(read('addon-package-obligations.ts')).not.toContain('SELECT ');
    expect(read('owner-projection-fragments.json')).not.toContain('addonHotel'); // Fam10: hotel settlement keys retired
  });

  test('retirement:ts-statements stays strictly lower than the r44 BEFORE=172 baseline', () => {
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
    expect(total).toBeLessThan(172);
  });
});
