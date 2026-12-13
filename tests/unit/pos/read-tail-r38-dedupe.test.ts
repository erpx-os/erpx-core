import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const occurrences = (text: string, needle: string) => text.split(needle).length - 1;

// Verbatim pre-r38 literal recorded from the AST of `pos-core.ts` at BEFORE=180
// (HEAD 77bc573d300d2b870938de0a5d230464d6488d08). Byte-identity oracle only,
// never a live query source. The two folded heads are sale-scoped by-id row
// reads on the caller's serializable unit; the trailing FOR UPDATE row lock,
// the single bind and the bind order are unchanged. Lane822 retires the
// owner-local renderer to the Rust owner registry (kind
// `core_readpossaleslock_542` in `owner_writes.rs`); both call sites resolve
// through `nativePosSaleByIdLockStatement`. No PMS fragment, advisory lock
// or cross-owner consumer is touched.
const ORACLE = 'SELECT * FROM pos_sales WHERE id=? FOR UPDATE';
const BRIDGE = 'nativePosSaleByIdLockStatement';

const FOLD = [
  { method: 'readPosSales1', bridge: 'nativePosSaleByIdLockStatement', bind: 'facts.saleId' },
  { method: 'readPosSales2', bridge: 'nativePosSaleByIdLockStatement', bind: 'facts.sale_id' },
] as const;

describe('POS read-tail r38 sales by-id lock-head dedupe', () => {
  test('the byte-identical head is authored only in the Rust owner registry, never in TypeScript', () => {
    const core = read('pos-core.ts');
    expect(core).not.toContain(ORACLE);
    expect(occurrences(core, ORACLE)).toBe(0);
    expect(core).toContain(BRIDGE);
    expect((ORACLE.match(/\?/g) ?? []).length).toBe(1);
    expect(ORACLE).toContain('FOR UPDATE');
    expect(ORACLE.startsWith('SELECT ')).toBe(true);
    const owner = read('owner_writes.rs');
    expect(owner).toContain('core_readpossaleslock_542');
    expect(owner).toContain(ORACLE);
    expect(read('native-pos-core-statement.ts')).toContain("'core_readpossaleslock_542'");
  });

  test('per-site byte oracles: both call sites delegate with the original bind expression and order', () => {
    const core = read('pos-core.ts');
    for (const site of FOLD) {
      const i = core.indexOf(`${site.method}:`);
      expect(i).toBeGreaterThanOrEqual(0);
      expect(core.slice(i, i + 240)).toContain(`${site.bridge}(db, ${site.bind})`);
    }
    expect(occurrences(core, 'nativePosSaleByIdLockStatement(db,')).toBe(2);
  });

  test('protected row locks, advisory lock, PMS fragments and registries stay untouched', () => {
    const core = read('pos-core.ts');
    expect((core.match(/FOR UPDATE/g) ?? []).length).toBe(0);
    expect(core).not.toContain('FOR UPDATE OF rp,r');
    expect(core).toContain("nativePosRun(db, facts.companyId, 'core_writecontext1_559', [facts.companyId])");
    expect(core).not.toContain('${pmsProjectionSources.pms_properties}');
    expect(core).toContain('nativePosPmsPropertyStatement(db, facts)');
    expect(read('pos.ts')).not.toContain('${pmsProjectionSources.pms_sources}');
    expect(read('pos.ts')).toContain('nativePosPmsSourceReversalStatement(db, facts)');
    expect(read('native-pos-day-report.ts')).toContain("'pos_day_report_");
    expect(read('native-pos-stripe-reads.ts')).toContain("'pos_stripe_");
    expect(read('pos-stripe.ts')).not.toContain('SELECT * FROM pos_sales WHERE id=? AND company_id=? FOR UPDATE');
    expect(read('owner_writes.rs')).toContain('assert_eq!(KINDS.len(), 278)');
  });

  test('retirement:ts-statements decreased 180 -> 173 (r42 continues below the r38 BEFORE=180 baseline)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(39);
    expect(total).toBeLessThan(180);
  });
});
