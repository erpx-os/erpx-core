import { createHash } from 'node:crypto';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';
import ts from 'typescript';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const commercialPath = resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts');
const commercial = existsSync(commercialPath) ? read('commercial-owner-projection-sources.ts') : '';
const finalRootPath = resolve(srcRoot, 'adapters/final-root-owner-projection-sources.ts');
const finalRoot = existsSync(finalRootPath) ? read('final-root-owner-projection-sources.ts') : '';
const sharedPath = resolve(srcRoot, 'adapters/followup-source-sql.ts');
const shared = existsSync(sharedPath) ? read('followup-source-sql.ts') : '';
const pricing = read('pricing.ts');

const sha = (value: string) => createHash('sha256').update(value).digest('hex');

// Pre-r30 inline literals copied from HEAD. Only the composition moved; every
// column, bind and relation stays byte-identical under the shared generators.
const pre = {
  commerce_customer_notification_settings: 'SELECT "company_id","adapter","version","updated_by","updated_at" FROM commerce_customer_notification_settings',
  commerce_customer_notifications: 'SELECT "id","company_id","branch_id","order_id","fulfillment_id","party_id","party_version","recipient_email","subject","body_text","adapter","status","version","attempts","next_attempt_at","lease_until","provider_message_id","sent_at","last_error","created_by","created_at","updated_at" FROM commerce_customer_notifications',
  customer_followups: 'SELECT "id","company_id","order_id","owner_id","due_date","next_action","status","outcome","version","created_by","created_at","updated_at" FROM customer_followups',
} as const;
const preSha = {
  commerce_customer_notification_settings: 'ba12dfdadd16a78f52b1d00de2444f9023e6feb52d2083f9cc2f12471dd9798a',
  commerce_customer_notifications: '5d98b0b949677262c4d6fbca156574e0ed68c0026322a282e98d954939604f86',
  customer_followups: 'a6bb226508b1c10292bb4f8c612a6e97bdd0b5c393d0f9beb2d54f37dfbe26f9',
} as const;

// The untouched r15 final-root family, re-checked through the shared alias.
const finalPre = {
  customer_contact_note_history: 'SELECT "id","note_id","version","action","body","reason","actor_id","created_at" FROM customer_contact_note_history',
  customer_contact_notes: 'SELECT "id","company_id","customer_id","order_id","channel","occurred_at","body","status","version","created_by","created_at","updated_at" FROM customer_contact_notes',
  customer_followup_events: 'SELECT "id","followup_id","version","action","actor_id","owner_id","due_date","reason","created_at" FROM customer_followup_events',
} as const;
const finalSha = {
  customer_contact_note_history: '40cf94521a4da22276882f76fdbd8a7a0378d653d5864a7a0a8c07553c3b1690',
  customer_contact_notes: '3428a0e4fc53dd82fab46d095b8ac4dc3f79f8d8eda4f1a6e52b43d79c8a55a2',
  customer_followup_events: '47e069faf399b6b2894e800fb5d616cfc6f3f15fe2f357df71181c9fd3ac5aae',
} as const;

const split = (literal: string): [string, string] => {
  const at = literal.indexOf(' FROM ');
  return [literal.slice('SELECT '.length, at), literal.slice(at + ' FROM '.length)];
};

const importsOf = (text: string): string[] => {
  const ast = ts.createSourceFile('source.ts', text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);
  return ast.statements
    .filter(ts.isImportDeclaration)
    .map(s => (s.moduleSpecifier as ts.StringLiteral).text);
};

describe('Sales read-tail r30 tableRead family', () => {
  test.each(Object.keys(pre) as (keyof typeof pre)[])(
    '%s projection stays retired in TS (lane 400, native-owned)',
    key => {
      expect(existsSync(commercialPath)).toBe(false); // lane400 file deleted, absence pin
      expect(commercial).not.toContain(pre[key]);
      expect(commercial).not.toContain(key);
      expect(sha(pre[key])).toBe(preSha[key]);
    },
  );

  test.each(Object.keys(finalPre) as (keyof typeof finalPre)[])(
    '%s final-root projection stays byte-identical through the shared alias',
    key => {
      // Lane 206: final-root TS projection retired (export {} stub).
      expect(existsSync(finalRootPath)).toBe(false); // lane206 file deleted, lane264 absence pin
      expect(finalRoot).not.toContain(finalPre[key]);
      expect(finalRoot).not.toContain(key);
      expect(sha(finalPre[key])).toBe(finalSha[key]);
    },
  );

  test('shared generator stays retired; pre-r30 literals remain only as hashes', () => {
    expect(existsSync(sharedPath)).toBe(false); // lane400 file deleted, absence pin
    for (const key of Object.keys(pre) as (keyof typeof pre)[]) {
      const [columns, table] = split(pre[key]);
      expect(`SELECT ${columns} FROM ${table}`).toBe(pre[key]);
      expect(sha(pre[key])).toBe(preSha[key]);
    }
    expect((shared.match(/const tableRead\s*=/g) ?? []).length).toBe(0);
    expect((shared.match(/SELECT/g) ?? []).length).toBe(0);
    expect(shared).not.toMatch(/INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE/i);
  });

  test('commercial and final-root stay deleted without compose cycle', () => {
    expect((commercial.match(/SELECT/g) ?? []).length).toBe(0);
    expect((commercial.match(/tableRead\(/g) ?? []).length).toBe(0);
    expect(existsSync(commercialPath)).toBe(false); // lane400 file deleted, absence pin
    expect(commercial).not.toMatch(/^  \w+: "SELECT /m);
    expect((finalRoot.match(/SELECT/g) ?? []).length).toBe(0);
    expect((finalRoot.match(/const tableRead\s*=/g) ?? []).length).toBe(0);
    expect(existsSync(finalRootPath)).toBe(false); // lane206 file deleted, lane264 absence pin
    expect((finalRoot.match(/tableRead\(/g) ?? []).length).toBe(0);
    expect(finalRoot).not.toContain('commerce_customer_notifications: commercialOwnerProjectionSources.commerce_customer_notifications,');
    expect(finalRoot).not.toContain('customer_followups: commercialOwnerProjectionSources.customer_followups,');

    const commercialImports = importsOf(commercial);
    const finalImports = importsOf(finalRoot);
    const sharedImports = importsOf(shared);
    expect(commercialImports).not.toContain('./followup-source-sql');
    expect(finalImports).not.toContain('./followup-source-sql');
    expect(finalImports).not.toContain('./commercial-owner-projection-sources');
    expect(sharedImports).not.toContain('./commercial-owner-projection-sources');
    expect(sharedImports).not.toContain('./final-root-owner-projection-sources');
    expect(sharedImports).not.toContain('./pricing-source-sql');
  });
});

describe('Sales read-tail r30 price-list head family retired to native', () => {
  test('Rust command-plan registry owns the pricing reads', () => {
    const rust = read('native_sales_read_sql.rs');
    for (const kind of [
      'sales_rd_pricing_list_by_id',
      'sales_rd_pricing_list_active_by_id',
      'sales_rd_pricing_list_active',
      'sales_rd_pricing_items_by_list_products',
    ]) expect(rust).toContain(kind);
    // Family-12: the unfiltered items kind retired from READS; its
    // #[cfg(test)] oracle constants stay, the successor stays live.
    const readsAt = rust.indexOf('const READS');
    const readsSection = rust.slice(readsAt, rust.indexOf('];', readsAt));
    expect(readsSection).not.toContain('READ_PRICING_ITEMS_BY_LIST,');
    expect(readsSection).toContain('READ_PRICING_ITEMS_BY_LIST_PRODUCTS,');
    expect(rust).toContain('SELECT * FROM sales_price_lists WHERE id=? AND company_id=?');
    expect(rust).toContain('SELECT * FROM sales_price_list_items WHERE price_list_id=?');
    expect(rust).toContain("product_id=ANY(string_to_array(?::text,',')) ORDER BY ordinal,id");
    expect(() => read('pricing-source-sql.ts')).toThrow();
  });

  test('pricing.ts transports identities with no inlined SQL head', () => {
    expect(importsOf(pricing)).toContain('./native-sales-read');
    expect(importsOf(pricing)).not.toContain('./pricing-source-sql');
    expect(pricing).not.toContain('priceListSelect(');
    expect(pricing).not.toContain('activeCurrencySql');
    expect(pricing).not.toContain("byKey('sales_price_list_items'");
    expect(pricing).not.toContain('SALES_RD_PRICING_LIST_BY_ID');
    expect(pricing).toContain("nativeSalesReadRows<Row>('sales_rd_pricing_items_by_list_products',[id,distinct.join(',')])");
    expect(pricing).not.toContain('SELECT * FROM sales_price_lists');
  });
});

describe('Sales read-tail r30 retirement check', () => {
  test('binds, locks, authorityScopeRead and native reads stay untouched', () => {
    const obligations = read('package-obligations.ts');
    const purchases = read('followup-purchases.ts');
    const pricingPurchases = read('pricing-purchases.ts');
    const native = read('native-sales-read.ts');
    const rustRegistry = readFileSync(resolve(srcRoot, 'adapters/native_sales_read_sql.rs'), 'utf8');
    expect(existsSync(sharedPath)).toBe(false); // lane400 retired; shared generator gone
    expect(shared).not.toContain('export const tableRead=');
    expect(shared).not.toContain('export const clockNowMs=');
    expect(shared).not.toContain('export const followupEvidencePrefix=');
    expect(shared).not.toContain('export const followupMetricPrefix=');
    expect(shared).not.toContain('authorityScopeRead');
    expect(pricingPurchases).toContain('sales_rd_pricing_scope_read');
    expect(purchases).not.toContain('LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE');
    expect(pricingPurchases).not.toContain('LOCK TABLE sales_price_lists,sales_price_list_items IN SHARE ROW EXCLUSIVE MODE');
    expect(obligations).toContain("'sales_lock_package_obligations'");
    expect(native).not.toContain('SALES_RD_PRICE_LIST_ACTIVE');
    // 69 at HEAD (pre-existing 2-kind sibling drift from the 71 pin) +1
    // pricing items-by-products kind (R8W475).
    expect((rustRegistry.match(/pub const RD_\w+: &str =/g) ?? []).length).toBe(70);
    expect(shared).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE/i);
    expect(commercial).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE/i);
    expect(finalRoot).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE/i);
  });

  test('retirement:ts-statements stays strictly below the r29 BEFORE=54 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r30 shares tableRead (-3) and priceListSelect (-1).
    // r33 folds the tail generator into the primary read generator (-1).
    // r35: delivery-presence head shared by order/return/notice guards (-1).
    // lane400: tableRead composer retired with sales commercial projection (-1).
    expect(total).toBe(0);
    expect(total).toBeLessThan(54);
  });
});
