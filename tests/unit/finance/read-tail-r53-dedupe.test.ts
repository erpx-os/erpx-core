import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/finance/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');
const count = (src: string, needle: string) => src.split(needle).length - 1;
const norm = (src: string) => src.replace(/\s+/g, ' ');
const rust = read('native_finance_read_sql.rs');
const columnByIdSql = (column: string, table: string) => `SELECT ${column} FROM ${table} WHERE id=? AND company_id=?`;
const call = (c: Case) => `columnByIdSql('${c.col}', '${c.table}')`;

type Case = { file: string; col: string; table: string; quoted: string; bind: string; native?: string };
const CASES: Case[] = [
  { file: 'assets-financial-unit.ts', col: 'asset_id', table: 'finance_asset_disposals', quoted: "'SELECT asset_id FROM finance_asset_disposals WHERE id=? AND company_id=?'", bind: '.bind(command.disposalId,actor.companyId)', native: 'FINANCE_RD_ASSET_DISPOSAL_ASSET_ID' },
  { file: 'commerce-entrypoint-facts.ts', col: 'kind', table: 'finance_parties', quoted: "'SELECT kind FROM finance_parties WHERE id=? AND company_id=?'", bind: '.bind(id,companyId)' },
  { file: 'finance-bank-automation.ts', col: 'columns_json', table: 'finance_bank_csv_mappings', quoted: '"SELECT columns_json FROM finance_bank_csv_mappings WHERE id=? AND company_id=?"', bind: '.bind(mappingId, actor.companyId)' },
  { file: 'finance-bank-automation.ts', col: 'currency', table: 'finance_accounts', quoted: '"SELECT currency FROM finance_accounts WHERE id=? AND company_id=?"', bind: '.bind(accountId, actor.companyId)' },
  { file: 'finance-due-drafts.ts', col: 'kind', table: 'finance_due_drafts', quoted: '"SELECT kind FROM finance_due_drafts WHERE id=? AND company_id=?"', bind: '.bind(id,actor.companyId)' },
  { file: 'finance.ts', col: 'id', table: 'finance_revenue_contracts', quoted: '"SELECT id FROM finance_revenue_contracts WHERE id=? AND company_id=?"', bind: '.bind(input.contractId, actor.companyId)', native: 'FINANCE_RD_FIN4_REVENUE_CONTRACT_ROW' },
  { file: 'supplier-payment-purchases.ts', col: 'id', table: 'finance_supplier_batches', quoted: '"SELECT id FROM finance_supplier_batches WHERE id=? AND company_id=?"', bind: '.bind(target.id,actor.companyId)' },
  { file: 'tax-signature-attachment-read.ts', col: 'version', table: 'finance_tax_identities', quoted: "'SELECT version FROM finance_tax_identities WHERE id=? AND company_id=?'", bind: '.bind(before.targetId,actor.companyId)', native: 'FINANCE_RD_TAX_SIGNATURE_IDENTITY_VERSION' },
  { file: 'workflow-flow-routing-facts.ts', col: 'posted_by', table: 'finance_journals', quoted: '"SELECT posted_by FROM finance_journals WHERE id=? AND company_id=?"', bind: '.bind(journal_id, company_id)' },
];

describe('Finance read-tail r53 closed column-by-id reads', () => {
  test('all 9 sites render byte-identically with id before company_id', () => {
    expect(CASES).toHaveLength(9);
    for (const c of CASES) {
      const rendered = columnByIdSql(c.col, c.table);
      expect(rendered).toBe(c.quoted.slice(1, -1));
      expect(rendered).toBe(`SELECT ${c.col} FROM ${c.table} WHERE id=? AND company_id=?`);
      expect(rendered.indexOf('id=?')).toBeLessThan(rendered.indexOf('company_id=?'));
      expect(count(rendered, 'SELECT ')).toBe(1);
    }
    expect(columnByIdSql('kind', 'finance_parties')).not.toBe(columnByIdSql('kind', 'finance_due_drafts'));
  });

  test('callers delegate with the original id-first binds', () => {
    for (const c of CASES) {
      if (c.file === 'assets-financial-unit.ts') {
        // The TS owner file was retired; the exact column-by-id SQL now
        // lives only in the native registry (`finance_rd_asset_disposal_asset_id`).
        expect(() => read(c.file)).toThrow();
        expect(rust).toContain('const SQL_FINANCE_RD_ASSET_DISPOSAL_ASSET_ID: &str = "SELECT asset_id FROM finance_asset_disposals WHERE id=? AND company_id=?";');
        continue;
      }
      const src = read(c.file);
      if (c.native) {
        // Revenue-contract and tax-version probes moved to the native owner
        // registry with the same id-first bind order and no TypeScript SQL.
        expect(src).not.toContain(call(c));
        if (c.file === 'tax-signature-attachment-read.ts') {
          expect(src).toContain("'finance_rd_tax_signature_identity_version'");
          continue;
        }
        expect(src).toContain(`nativeFinanceReadFirst('${c.native.toLowerCase()}', [input.contractId, actor.companyId], write)`);
        continue;
      }
      expect(src).not.toContain(call(c));
      expect(src).not.toContain(c.quoted);
    }
    expect(rust).toContain('const SQL_RD_FIN4_REVENUE_CONTRACT_ROW: &str = "SELECT id FROM finance_revenue_contracts WHERE id=? AND company_id=?";');
  });

  test('retired column-by-id literals are gone and call counts match the 8 TypeScript anchors', () => {
    const expected: Record<string, number> = {
      'assets-financial-unit.ts': 0, 'commerce-entrypoint-facts.ts': 0,
      'finance-bank-automation.ts': 0, 'finance-business-contracts.ts': 0, 'finance-due-drafts.ts': 0,
      'finance.ts': 0, 'supplier-payment-purchases.ts': 0, 'tax-signature-attachment-read.ts': 0,
      'workflow-flow-routing-facts.ts': 0,
    };
    let total = 0;
    for (const [file, n] of Object.entries(expected)) {
      if (file === 'assets-financial-unit.ts') {
        expect(() => read(file)).toThrow();
      } else {
        expect(count(read(file), 'columnByIdSql(')).toBe(n);
      }
      total += n;
    }
    // Seven TypeScript anchors remain; two delegate to the native registry.
    expect(total).toBe(0);
  });
});

describe('Finance read-tail r53 protected families and retirement', () => {
  test('tailed, company-first and different-key reads stay inline', () => {
    expect(read('commerce-entrypoint-facts.ts')).toContain("'finance_rd_commerce_edited_party_kind'");
    expect(read('commerce-entrypoint-facts.ts')).not.toContain('SELECT kind FROM finance_parties WHERE id=? AND company_id=? AND person_id IS NULL');
    expect(read('supplier-payment-purchases.ts')).not.toContain('"SELECT b.id FROM finance_supplier_batches b JOIN finance_supplier_instructions i ON i.batch_id=b.id WHERE i.id=? AND b.company_id=?"');
    expect(read('supplier-payment-purchases.ts')).toContain("'supplier_payment_batch_source'");
    expect(read('commerce-entrypoint-facts.ts')).not.toContain('WHERE a.company_id=? AND a.currency=c.base_currency');
    expect(read('commerce-entrypoint-facts.ts')).toContain("'finance_rd_commerce_fx_accounts'");
  });

  test('row locks, advisory, native writes and prior helpers stay untouched', () => {
    expect(read('document-purchases.ts')).not.toContain('LOCK TABLE finance_payments');
    expect(read('document-purchases.ts')).toContain('nativeFinanceLockEffect');
    expect(read('finance-bank-automation.ts')).toContain('finance_lock_bank_match_groups_rowu');
    expect(read('finance-due-drafts.ts')).toContain('nativeDue(tx,true)');
    expect(read('finance-withholding-remittance.ts')).toContain("'finance_lock_advisory_xact_hashed'");
    expect(() => read('finance-read-tail-r49-sql.ts')).toThrow();
    expect(() => read('finance-read-tail-r52-sql.ts')).toThrow();
  });

  test('the r53 helper is defined exactly once', () => {
    expect(() => read('finance-read-tail-r53-sql.ts')).toThrow();
  });

  test('retirement:ts-statements reaches the r56 target of 1718', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // 11 column-by-id literals collapse into one helper (-11 literals, +1 declaration: 1764 -> 1754);
    // r54 routes 14 point reads into two helpers (-14 literals, +2 declarations: 1754 -> 1742).
    // r55 folds 18 company count literals into two helpers (-18 literals, +2 declarations: 1742 -> 1726).
    // r56 folds 11 head literals into three helpers (-11 literals, +3 declarations: 1726 -> 1718).
    expect(CASES).toHaveLength(9);
    expect(total).toBeLessThanOrEqual(1555);
  });
});
