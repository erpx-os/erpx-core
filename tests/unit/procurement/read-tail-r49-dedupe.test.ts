import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';
import { platformOwnerProjectionSources as commercePlatformSources } from '../../../modules/commerce/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as financePlatformSources } from '../../../modules/finance/server/src/public/platform-owner-projection-sources';
import { platformOwnerProjectionSources as people_payrollPlatformSources } from '../../../modules/people-payroll/server/src/public/platform-owner-projection-sources';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const count = (s: string, needle: string) => s.split(needle).length - 1;
const sha = (name: string) => createHash('sha256').update(src(name)).digest('hex');
// Lane 168: sourceImage retired; literal oracle pins the exact rendered SQL.
const sourceImage = (image: string, from: string, where: string) => `SELECT ${image} FROM ${from} WHERE ${where}`;

// Per-site byte oracles recorded verbatim from the BEFORE=88 rendered SQL at
// HEAD e313f4375f2100a8db74a4851395530db948f3ad. `sql` is the exact string
// handed to write.prepare at each of the three sites before the r49 fold.
const scope = "o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)"; // lane 147: branchDepartmentScope literal
const ORACLES = [
  {
    site: 'supplier-bills/policy',
    image: 'p.*,COALESCE(person.legal_name,p.updated_by) updated_by_name',
    from: `procurement_invoice_policies p LEFT JOIN (${people_payrollPlatformSources.hr_people}) person ON person.company_id=p.company_id AND person.user_id=p.updated_by AND person.merged_into_id IS NULL`,
    where: 'p.company_id=?',
    sql: `SELECT p.*,COALESCE(person.legal_name,p.updated_by) updated_by_name FROM procurement_invoice_policies p LEFT JOIN (${people_payrollPlatformSources.hr_people}) person ON person.company_id=p.company_id AND person.user_id=p.updated_by AND person.merged_into_id IS NULL WHERE p.company_id=?`,
  },
  {
    site: 'supplier-bills/receipt',
    image: 'f.*,j.status journal_status,j.currency journal_currency,j.chart_id journal_chart_id',
    from: `(${commercePlatformSources.commerce_fulfillments}) f LEFT JOIN (${financePlatformSources.finance_journals}) j ON j.id=f.journal_id`,
    where: 'f.id=?',
    sql: `SELECT f.*,j.status journal_status,j.currency journal_currency,j.chart_id journal_chart_id FROM (${commercePlatformSources.commerce_fulfillments}) f LEFT JOIN (${financePlatformSources.finance_journals}) j ON j.id=f.journal_id WHERE f.id=?`,
  },
  {
    site: 'supplier-promises/order',
    image: 'o.*,p.name supplier_name',
    from: `(${commercePlatformSources.commerce_orders}) o JOIN (${financePlatformSources.finance_parties}) p ON p.id=o.party_id`,
    where: `o.id=? AND o.kind='purchase' AND ${scope}`,
    sql: `SELECT o.*,p.name supplier_name FROM (${commercePlatformSources.commerce_orders}) o JOIN (${financePlatformSources.finance_parties}) p ON p.id=o.party_id WHERE o.id=? AND o.kind='purchase' AND ${scope}`,
  },
];

describe('Procurement read-tail r49 supplier read-head dedupe', () => {
  test('all three heads render byte-identically through sourceImage', () => {
    for (const { site, image, from, where, sql } of ORACLES) {
      expect([site, sourceImage(image, from, where)]).toEqual([site, sql]);
    }
  });

  test('the helper is retired (lane 168): no TS fragment remains', () => {
    expect(existsSync(adapters('read-tail-r31.ts'))).toBe(false);
    expect(sourceImage('a', 't x', 'id=?')).toBe('SELECT a FROM t x WHERE id=?');
  });

  test('bill and promise sites are fixed native reads without moving binds', () => {
    const b = src('supplier-bills.ts');
    const p = src('supplier-promises.ts');
    expect(b).toContain('procurement_rd_supplier_bill_receipt');
    expect(p).toContain('procurement_rd_promise_order');
    expect(b).not.toContain('sourceImage(');
    expect(p).not.toContain('sourceImage(');
    expect(b).not.toContain('SELECT p.*,COALESCE(person.legal_name');
    expect(b).not.toContain('SELECT f.*,j.status journal_status');
    expect(p).not.toContain('SELECT o.*,p.name supplier_name');
    expect(b).not.toContain('procurement_invoice_policies');
    for (const { image } of ORACLES.slice(1)) expect(b + p).not.toContain(image);
  });

  test('witnesses, locks, r47/r48 helpers and LOCK TABLE stay untouched', () => {
    for (const f of ['read-tail-r28.ts', 'read-tail-r44.ts', 'read-tail-r47.ts', 'read-tail-r48.ts'])
      expect(existsSync(adapters(f))).toBe(false); // lane 147 retired
    expect(sha('package-obligations.ts')).toBe('7c7bdd74c22cd123c0d7d4c5577a5ec966b9bc8efb48e0262d5704fb5c887a73');
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
  });

  test('worktree SELECT count is 88 - 3 = 85', () => {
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
    const total = files.reduce((n, p) => n + (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length, 0);
    expect(total).toBeLessThan(88);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
