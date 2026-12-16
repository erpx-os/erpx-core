import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';

const src = (name: string) => readFileSync(
  new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url), 'utf8',
);
const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);

describe('Procurement read-tail r43 parameterized family dedupe', () => {
  test('eligiblePurchaseCount and memberScopeExclusion are retired (lane 147)', () => {
    expect(existsSync(adapters('read-tail-r24.ts'))).toBe(false);
    expect(src('supplier-bills.ts')).toContain('procurement_rd_supplier_bill_work_eligible');
    expect(src('supplier-bills.ts')).not.toContain('eligiblePurchaseCount(');
    expect(src('supplier-bills.ts')).not.toContain('memberScopeExclusion(');
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_work_rows');
    expect(src('supplier-promises.ts')).toContain('procurement_rd_promise_work_rows');
  });

  test('expenseAccountBy is retired (lane 147)', () => {
    expect(existsSync(adapters('read-tail-r20.ts'))).toBe(false); // lane 168 retired
    expect(src('supplier-bills.ts')).toContain('procurement_rd_supplier_bill_expense_accounts');
    expect(src('supplier-bills.ts')).not.toContain('expenseAccountBy(');
  });

  test('settingsRead is retired (lane 147)', () => {
    expect(existsSync(adapters('read-tail-r27.ts'))).toBe(false);
    expect(src('rfqs.ts')).toContain('procurement_rd_rfq_currency_guard');
    expect(src('rfqs.ts')).not.toContain('settingsRead');
    expect(src('supplier-bills.ts')).not.toContain('settingsRead');
  });

  test('callers use the parameterized helpers and keep no inline family fragments', () => {
    const bills = src('supplier-bills.ts');
    expect(bills).toContain('procurement_rd_supplier_bill_work_eligible');
    expect(bills).toContain('procurement_rd_supplier_bill_expense_accounts');
    expect(bills).not.toContain('eligiblePurchaseCount(');
    expect(bills).not.toContain('memberScopeExclusion(');
    expect(bills).not.toContain('expenseAccountBy(');
    expect(bills).not.toContain('SELECT count(DISTINCT c.user_id) n FROM (${identity_accessPlatformSources.assignments})');
    expect(bills).not.toContain('SELECT a.id,a.code,a.name FROM (${financePlatformSources.finance_accounts})');
    expect(bills).not.toContain("settingsRead(\"*\",commercePlatformSources.commerce_settings)");
    expect(bills).not.toContain(".bind(actor.companyId,row.branch_id,row.department_id,row.created_by,row.created_by).first('n')");
    expect(bills).not.toContain('.bind(actor.companyId, bill.chart_id).all<Row>()');
    const rfqs = src('rfqs.ts');
    expect(rfqs).toContain('procurement_rd_rfq_currency_guard');
    expect(rfqs).not.toContain('EXISTS(SELECT 1 FROM (${commercePlatformSources.commerce_settings}) commerce_settings WHERE company_id=? AND currency=?)');
    expect(rfqs).not.toContain('currencyRead');
    expect(rfqs).toContain('procurement_rd_rfq_currency');
  });

  test('no write, lock, command_receipts or r17-r41 helper export was touched', () => {
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false); // lane 168 retired
    expect(existsSync(adapters('read-tail-r19.ts'))).toBe(false); // lane 186 retired tableRead
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false); // OCW956 retired r33 quotedProjection to Rust-owned JSON contract; lane 254 retired r35 quotedFromSource; lane 147 retired r24/r26/r27/r28/r29/r32/r34/r38/r40/r41
    expect(src('purchases.ts')).toContain('procurement_lock_source_');
    expect(src('attachment-purchases.ts')).toContain('procurement_lock_attachment_');
  });

  test('worktree SELECT count is strictly lower than the recorded BEFORE=106', () => {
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
    expect(total).toBeLessThan(106);
    expect(total).toBe(0); // retire.procurement.native-read-r46 retired bill-source-sql/r23/r25/r39/r50/r52 TS fragments to Rust fragment kinds (8 -> 4); lane 168 retired r20 receiptCount, r19 requestOrderLink/receiptImage, read-tail-sql pointRead/orderedRead/workforce/inList, r25 sourceScopeExists, r21/r22/r51/r31/r54/r53 (22 -> 11); lane 186 retired tableRead (11 -> 10); lane 254 retired r35 quotedFromSource (10 -> 9); retire.procurement.read-tail-r45 lane retired dead returnedWithoutReplacement TS duplicate (9 -> 8); OCW956 retired r33 quotedProjection to Rust-owned JSON contract (4 -> 3); R7T9W27 retired record-purchases promise-source head to procurement_frag_promise_source_visible (3 -> 2); R8W629 retired record-purchases purchase-clock fragment to Rust procurement_frag_purchase_clock_* kinds (2 -> 0).
  });
});
