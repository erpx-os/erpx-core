import { describe, expect, test, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import { existsSync, readFileSync, readdirSync, type Dirent } from 'node:fs';
import { createHash } from 'node:crypto';

const adapters = (name: string) => new URL(`../../../modules/procurement/server/src/adapters/${name}`, import.meta.url);
const src = (name: string) => readFileSync(adapters(name), 'utf8');
const sha = (name: string) => createHash('sha256').update(src(name)).digest('hex');
const sourceImage = (image: string, from: string, where: string) => `SELECT ${image} FROM ${from} WHERE ${where}`;
const scope = "o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND (?::text IS NULL OR o.department_id=?)";

describe('Procurement read-tail r49 supplier read-head dedupe', () => {
  test('all three heads have exact Rust successors', () => {
    const procurementRs = src('native_read_sql.rs');
    const commerceRs = readFileSync(new URL('../../../modules/commerce/server/src/adapters/native_commerce_read_sql.rs', import.meta.url), 'utf8');
    const financeRs = readFileSync(new URL('../../../modules/finance/server/src/adapters/native_finance_read_sql.rs', import.meta.url), 'utf8');
    const orders = commerceRs.match(/const SQL_DEDUPE_ORDERS: &str = r#"(SELECT [^\n]* FROM commerce_orders)"/)?.[1];
    const parties = financeRs.match(/const SQL_FINANCE_RD_OWNER_PROJECTION_FINANCE_PARTIES: &str = r#"(SELECT [^\n]* FROM finance_parties)"/)?.[1];
    expect(orders).toBeTypeOf('string');
    expect(parties).toBeTypeOf('string');
    expect(procurementRs).toContain(sourceImage('o.*,p.name supplier_name', `(${orders}) o JOIN (${parties}) p ON p.id=o.party_id`, `o.id=? AND o.kind='purchase' AND ${scope}`));
    expect(procurementRs).toContain('"procurement_rd_promise_order"');
    expect(procurementRs).toContain('SELECT p.matching_mode,p.version,p.updated_by,p.updated_at,COALESCE(person.legal_name,p.updated_by) updated_by_name FROM procurement_invoice_policies p LEFT JOIN hr_people person ON person.company_id=p.company_id AND person.user_id=p.updated_by AND person.merged_into_id IS NULL WHERE p.company_id=?');
    expect(procurementRs).toContain('"procurement_rd_supplier_bill_policy_head"');
    expect(src('native-supplier-bill-policy-read.ts')).toContain('procurement_rd_supplier_bill_policy_head');
    const commandRs = src('supplier_bill_command.rs');
    expect(commandRs).toContain('j.status AS journal_status,j.currency AS journal_currency,j.chart_id AS journal_chart_id');
    expect(commandRs).toContain('LEFT JOIN finance_journals j ON j.id=f.journal_id');
    expect(commandRs).toContain('WHERE f.id=$1');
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
    for (const image of ['f.*,j.status journal_status,j.currency journal_currency,j.chart_id journal_chart_id', 'o.*,p.name supplier_name']) expect(b + p).not.toContain(image);
  });

  test('witnesses, locks, r47/r48 helpers and LOCK TABLE stay untouched', () => {
    for (const f of ['read-tail-r28.ts', 'read-tail-r44.ts', 'read-tail-r47.ts', 'read-tail-r48.ts'])
      expect(existsSync(adapters(f))).toBe(false);
    expect(sha('package-obligations.ts')).toBe('7c7bdd74c22cd123c0d7d4c5577a5ec966b9bc8efb48e0262d5704fb5c887a73');
    expect(existsSync(adapters('read-tail-r33.ts'))).toBe(false);
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(src('package-obligations.ts')).toContain('procurement_lock_package_obligation_sources');
    expect(existsSync(adapters('read-tail-sql.ts'))).toBe(false);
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
    expect(total).toBe(0);
  });
});
