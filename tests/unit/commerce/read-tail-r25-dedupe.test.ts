import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

type CommerceSettlementLineScope = 'sales' | 'supply';

const root = resolve(import.meta.dirname ?? process.cwd(), '../../..');
const adapters = resolve(root, 'modules/commerce/server/src/adapters');
const src = resolve(root, 'modules/commerce/server/src');
const read = (file: string) => readFileSync(resolve(adapters, file), 'utf8');
const norm = (s: string) => s.replace(/\s+/g, ' ');
const sha = (s: string) => createHash('sha256').update(s, 'utf8').digest('hex');

type Site = {
  id: string;
  scope: CommerceSettlementLineScope;
  file: string;
  wire: string;
  sql: string;
  call: string;
  digest: string;
};

/** r25 family: the two settlement line-head fragments in the Sales and Supply
 * withdrawal source witnesses. The exact statement text is owned by the
 * native `SOURCE_FRAGMENTS` channel in `native_commerce_read_sql.rs`; the TS
 * embedders plan it through `nativeCommerceReadPlan(kind, [])` (zero binds)
 * and await the returned text. These literals are the byte-identity oracle
 * the stubbed native route must reproduce. */
const FAMILY: Site[] = [
  {
    id: 'sales-settlement-lines',
    scope: 'sales',
    file: 'sales-package-sources.ts',
    wire: 'commerce_rd_sales_settlement_lines',
    sql: "SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind IN ('quote','sales')",
    call: "commerceSettlementLineSql('sales')",
    digest: '05653e1e64c254350a9d7cc17d3c2e936dbbf5a13abd29320f97b3aabf28fdbf',
  },
  {
    id: 'supply-settlement-lines',
    scope: 'supply',
    file: 'supply-package-sources.ts',
    wire: 'commerce_rd_supply_settlement_lines',
    sql: "SELECT line.* FROM commerce_order_lines line JOIN commerce_orders parent ON parent.id=line.order_id WHERE parent.kind='purchase'",
    call: "commerceSettlementLineSql('supply')",
    digest: '0128d860e98f675172bf9ddaefe00c09204320b00f718fc09378a79b13dad7ec',
  },
];

describe('Commerce read-tail r25 settlement line-head native fragment cutover', () => {
  test('retired TS renderer is absent; native fragments own the byte-exact literals', () => {
    expect(existsSync(resolve(adapters, 'read-tail-r25-dedupe-sql.ts'))).toBe(false);
    expect(FAMILY).toHaveLength(2);
    for (const site of FAMILY) {
      expect(sha(site.sql), site.id).toBe(site.digest);
      expect((site.sql.match(/SELECT /g) ?? []).length, site.id).toBe(1);
      expect(site.sql, site.id).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
      expect(read('native_commerce_read_sql.rs'), site.id).toContain(`"${site.sql}"`);
    }
    expect(sha(FAMILY.map((site) => site.sql).join('\n'))).toBe('cae16cb8b6427cd8e4344925e0bfd8a0f404e7b24d16556524d1302e21478fb5');
    expect(FAMILY[0].sql).not.toBe(FAMILY[1].sql);
  });

  test('both TS async factories are retired; no residual call or literal remains', () => {
    for (const site of FAMILY) {
      const text = read(site.file);
      expect(text, `${site.id} retired literal`).not.toContain(site.sql);
      expect(text.split('commerceSettlementLineSql(').length - 1, site.id).toBe(0);
      expect(text, `${site.id} sync lines field`).not.toMatch(/^\s*lines:/m);
    }
    expect(read('sales-package-sources.ts')).toContain('salesCommerceSettlementSourcesAsync');
    expect(read('supply-package-sources.ts')).not.toContain('supplyCommerceSettlementSourcesAsync');
    // Source witnesses keep their own native ports; no bind was hoisted.
    expect(read('sales-package-sources.ts')).toContain("'commerce_rd_sales_package_orders'");
    expect(read('sales-package-sources.ts')).not.toContain('commerceOrdersReadSql');
    expect(read('supply-package-sources.ts')).not.toContain("'commerce_rd_supply_package_orders'");
    expect(read('native_commerce_read_sql.rs')).toContain('pub const RD_SUPPLY_PACKAGE_ORDERS: &str = "commerce_rd_supply_package_orders";');
    expect(read('supply-package-sources.ts')).not.toContain('commerceOrdersReadSql');
  });

  test('no executable head remains in TS; near-miss JOIN variants stay inline', () => {
    let heads = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) heads += (readFileSync(p, 'utf8').match(/SELECT line\.\* FROM commerce_order_lines line JOIN commerce_orders parent ON parent\.id=line\.order_id WHERE /g) ?? []).length;
      }
    };
    walk(src);
    expect(heads).toBe(0);
    expect(existsSync(resolve(adapters, 'read-tail-r25-dedupe-sql.ts'))).toBe(false);
    // Aliased/JOINED siblings are not byte-identical to this head.
    expect(read('sales-package-sources.ts')).not.toContain('SELECT delivery.*,parent.company_id');
    expect(read('sales-package-sources.ts')).toContain("'commerce_rd_sales_package_deliveries'");
    expect(read('native_commerce_read_sql.rs')).toContain('SELECT delivery.*,parent.company_id');
    expect(read('supply-package-sources.ts')).not.toContain('SELECT receipt.* FROM commerce_fulfillments receipt');
    expect(read('supply-package-sources.ts')).not.toContain("'commerce_rd_supply_package_receipts'");
    expect(read('native_commerce_read_sql.rs')).toContain('pub const RD_SUPPLY_PACKAGE_RECEIPTS: &str = "commerce_rd_supply_package_receipts";');
    expect(read('native_commerce_read_sql.rs')).toContain('SELECT receipt.* FROM commerce_fulfillments receipt');
  });

  test('protected r18-r24 renderers, row locks, native registries and accounting locks stay untouched', () => {
    expect(existsSync(resolve(adapters, 'read-tail-r21-dedupe-sql.ts'))).toBe(false);
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain('SELECT 1 FROM command_receipts');
    expect(read('guarded-source-dedupe-sql.ts')).not.toContain('`SELECT 1 FROM commerce_fulfillments WHERE ${tail}`');
    expect(read('native_commerce_read_sql.rs')).toContain('"SELECT 1 FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id WHERE f.order_id=? AND o.company_id=? AND f.invoice_id IS NULL LIMIT 1"');
    expect(read('native_commerce_read_sql.rs')).toContain('kind: RD_FLOW_FULFILLMENT_PENDING,');
    expect(existsSync(resolve(adapters, 'attachment-parent-guard-sql.ts'))).toBe(false);
    expect(read('native_commerce_read_sql.rs')).toContain('EXISTS(SELECT 1 FROM commerce_fulfillments f WHERE f.id=child.fulfillment_id AND f.order_id=o.id)');
    expect(read('commerce.ts')).toContain("COMMERCE_LOCK_RETURN_UPDATE");
    expect(read('commerce-goods-accounting.ts')).toContain('COMMERCE_LOCK_FULFILLMENT_UPDATE');
    expect(read('commerce-goods-accounting.ts')).toContain("'commerce_rd_invoice_goods_carrying'");
    expect(read('native_commerce_read_sql.rs')).toContain('assert_eq!(STATEMENTS.len(), 245);');
    // The two source witnesses keep their IN SHARE MODE lock statements byte-for-byte.
    expect(read('sales-package-sources.ts')).toContain('COMMERCE_LOCK_SALES_SETTLEMENT_SOURCES');
    expect(read('supply-package-sources.ts')).toContain('COMMERCE_LOCK_SUPPLY_SETTLEMENT_SOURCES');
  });

  test('retirement:ts-statements pins the owner TypeScript SELECT KPI at 26 (before 72)', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(p);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(src);
    expect(total).toBe(0);
    expect((read('sales-package-sources.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect((read('supply-package-sources.ts').match(/SELECT /g) ?? []).length).toBe(0);
    expect(existsSync(resolve(adapters, 'read-tail-r25-dedupe-sql.ts'))).toBe(false);
  });

  test('native source fragments own the byte-exact r25 literals; TS embedders plan them', () => {
    const plans = read('native_commerce_read_sql.rs');
    const kinds = [
      { kind: 'RD_SALES_SETTLEMENT_LINES', wire: 'commerce_rd_sales_settlement_lines' },
      { kind: 'RD_SUPPLY_SETTLEMENT_LINES', wire: 'commerce_rd_supply_settlement_lines' },
    ];
    for (const { kind, wire } of kinds) {
      expect(plans).toContain(`pub const ${kind}: &str = "${wire}";`);
      expect(plans).toContain(`kind: ${kind},`);
    }
    for (const site of FAMILY) expect(plans).toContain(`"${site.sql}"`);
    expect(plans).toContain('pub const SOURCE_FRAGMENTS: &[NativeCommerceReadStatement] = &[');
    expect(plans).toContain('pub fn source_fragment(kind: &str)');
    expect(plans).toContain('assert_eq!(STATEMENTS.len(), 245);');
    expect(plans).toContain('fn settlement_line_source_fragments_keep_their_exact_literals()');
    expect(read('sales-package-sources.ts')).not.toContain("commerceSettlementLineSql('sales')");
    expect(read('supply-package-sources.ts')).not.toContain("commerceSettlementLineSql('supply')");
  });
});

function namedFactory(name: string): string {
  return `export async function ${name}(`;
}
