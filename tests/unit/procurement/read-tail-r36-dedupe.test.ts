import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

// retire.procurement.read-tail-r36: "procurement calendar snapshot native
// cutover (round 36)". The three calendar facts reads (supplier promises,
// supplier bills, procurement RFQs) plan their SQL in Rust
// (`native_read_sql.rs` RD_CALENDAR_* kinds); the TypeScript adapters are
// thin fail-closed transport shims over `nativeProcurementReadAll`. There is
// no round-specific `read-tail-r36.ts` helper and no SQL literal left in the
// calendar adapters. The shims themselves are RETAINED: live consumers sit
// outside this owner's allowlist (work-projection calendar adapters and the
// Finance re-export, pinned in the third test), so deleting the procurement
// adapters/public barrels awaits a cross-owner slice.
const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const pub = (name: string) => new URL(`../../../modules/procurement/server/src/public/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const readRel = (rel: string) => readFileSync(new URL(`../../../${rel}`, import.meta.url), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;

const CALENDAR = [
  {
    file: 'calendar-supplier-promises-facts.ts',
    fn: 'calendarSupplierPromisesProcurementFacts',
    predicate: 'procurementSourcePredicate(db,actor,"o")',
    kinds: [
      'procurement_rd_calendar_supplier_promises_disabled',
      'procurement_rd_calendar_supplier_promises_denied',
      'procurement_rd_calendar_supplier_promises_enforced',
      'procurement_rd_calendar_supplier_promises_shadow',
    ],
    binds: [17, 17, 25, 25],
  },
  {
    file: 'calendar-supplier-bills-facts.ts',
    fn: 'calendarSupplierBillsProcurementFacts',
    predicate: 'supplierBillSourcePredicate(db,actor,"r")',
    kinds: [
      'procurement_rd_calendar_supplier_bills_disabled',
      'procurement_rd_calendar_supplier_bills_denied',
      'procurement_rd_calendar_supplier_bills_enforced',
      'procurement_rd_calendar_supplier_bills_shadow',
    ],
    binds: [16, 16, 24, 24],
  },
  {
    file: 'calendar-procurement-rfqs-facts.ts',
    fn: 'calendarProcurementRfqsProcurementFacts',
    predicate: 'procurementSourcePredicate(db,actor,"r")',
    kinds: [
      'procurement_rd_calendar_procurement_rfqs_disabled',
      'procurement_rd_calendar_procurement_rfqs_denied',
      'procurement_rd_calendar_procurement_rfqs_enforced',
      'procurement_rd_calendar_procurement_rfqs_shadow',
    ],
    binds: [17, 17, 25, 25],
  },
] as const;

describe('Procurement read-tail r36 calendar snapshot retired to Rust', () => {
  test('no r36 helper remains and each calendar adapter is a SQL-free native shim', () => {
    expect(existsSync(adapters('read-tail-r36.ts'))).toBe(false);
    for (const { file, fn, predicate, kinds } of CALENDAR) {
      const s = src(file);
      expect(s, file).toContain(`export function ${fn}(`);
      expect(s, file).toContain(predicate);
      expect(s, file).toContain('nativeProcurementReadAll');
      expect(s, file).not.toContain('SELECT ');
      expect(s, file).not.toContain('calendarScopedListRead(');
      // Exactly the four scope-mode kinds for this fact, no others.
      for (const kind of kinds) expect(s, file).toContain(`'${kind}'`);
      expect(count(s, 'procurement_rd_calendar_')).toBe(4);
      // Public barrel re-exports the same symbol for cross-owner consumers.
      expect(readFileSync(pub(file), 'utf8'), file).toContain(fn);
    }
  });

  test('Rust owns all twelve calendar kinds with bind counts matching the TS arrays', () => {
    const rust = src('native_read_sql.rs');
    expect(rust).toContain('fn calendar_and_package_obligation_reads_match_retired_typescript_literals');
    for (const { kinds, binds } of CALENDAR) {
      kinds.forEach((kind, i) => {
        const constName = `RD_${kind.replace('procurement_rd_', '').toUpperCase()}`;
        expect(rust, kind).toContain(`pub const ${constName}: &str = "${kind}"`);
        // Registered in the statement table and arity-fenced to the TS bind array
        // (base facts + 0 scope args in disabled/denied, +8 in shadow/enforced, + limit).
        expect(rust, kind).toContain(`READ_${constName.replace(/^RD_/, '')},`);
        const decl = new RegExp(
          `kind: ${constName},[\\s\\S]{0,4000}?bind_count: ${binds[i]},`,
        );
        expect(rust, kind).toMatch(decl);
      });
    }
  });

  test('retained shim stays: live cross-owner consumers still import the procurement facts', () => {
    // Deleting the procurement adapters/public barrels would break these
    // consumers, which live outside modules/procurement/server/src/** (and
    // modules/procurement/server/package.json exports). That cross-owner
    // rewiring is the remaining blocker for full shim retirement.
    const promises = readRel('modules/work-projection/server/src/adapters/calendar/supplier-promises.ts');
    expect(promises).toContain('calendarSupplierPromisesProcurementFacts');
    expect(promises).toContain('@erpx/procurement-server/public/calendar-supplier-promises-facts');
    const rfqs = readRel('modules/work-projection/server/src/adapters/calendar/procurement-rfqs.ts');
    expect(rfqs).toContain('calendarProcurementRfqsProcurementFacts');
    expect(rfqs).toContain('@erpx/procurement-server/public/calendar-procurement-rfqs-facts');
    const financeBills = readRel('modules/finance/server/src/adapters/calendar-supplier-bills-facts.ts');
    expect(financeBills).toContain('calendarSupplierBillsProcurementFacts as calendarSupplierBillsFinanceFacts');
    expect(financeBills).toContain('@erpx/procurement-server/public/calendar-supplier-bills-facts');
    const wpBills = readRel('modules/work-projection/server/src/adapters/calendar/supplier-bills.ts');
    expect(wpBills).toContain('calendarSupplierBillsFinanceFacts');
  });

  test('calendar adapters contribute zero SELECT literals to the procurement TS total', () => {
    for (const { file } of CALENDAR) expect(count(src(file), 'SELECT '), file).toBe(0);
    const root = new URL('../../../modules/procurement/server/src/', import.meta.url);
    const files: URL[] = [];
    const walk = (dir: URL) => {
      for (const entry of readdirSync(dir, { withFileTypes: true }) as Dirent[]) {
        const p = new URL(entry.name + (entry.isDirectory() ? '/' : ''), dir);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) files.push(p);
      }
    };
    walk(root);
    const total = files.reduce((n, p) => n + count(readFileSync(p, 'utf8'), 'SELECT '), 0);
    // Residual 0 = record-purchases clock predicate retired to Rust procurement_frag_purchase_clock_* kinds (R8W629, 2 -> 0);
    // R7T9W27 retired promise-source head and OCW956 retired read-tail-r33 quotedProjection earlier in the chain.
    expect(total).toBe(0); // R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
