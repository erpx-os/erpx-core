import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const srcRoot = resolve(__dirname, '../../../modules/sales/server/src');
const src = existsSync(resolve(srcRoot, 'adapters/final-root-owner-projection-sources.ts'))
  ? readFileSync(resolve(srcRoot, 'adapters/final-root-owner-projection-sources.ts'), 'utf8') : '';
const commercialSrc = existsSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts'))
  ? readFileSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts'), 'utf8') : '';

// Pre-dedupe literals copied from HEAD, used only as the byte-identity oracle.
const pre = {
  customer_contact_note_history: 'SELECT "id","note_id","version","action","body","reason","actor_id","created_at" FROM customer_contact_note_history',
  customer_contact_notes: 'SELECT "id","company_id","customer_id","order_id","channel","occurred_at","body","status","version","created_by","created_at","updated_at" FROM customer_contact_notes',
  customer_followup_events: 'SELECT "id","followup_id","version","action","actor_id","owner_id","due_date","reason","created_at" FROM customer_followup_events',
} as const;

describe('Sales read-tail r15 tableRead family', () => {
  test.each(Object.entries(pre) as [keyof typeof pre, string][])(
    '%s stays byte-identical to the pre-dedupe literal',
    (key, literal) => {
      // Lane 206: the final-root TS projection is retired (file deleted);
      // its literal must not reappear in TypeScript.
      expect(existsSync(resolve(srcRoot, 'adapters/final-root-owner-projection-sources.ts'))).toBe(false);
      expect(src).not.toContain(literal);
      expect(src).not.toContain(key);
    },
  );

  test('the family generator and its commercial callers stay retired (lane 400)', () => {
    expect(src.match(/const tableRead\s*=/g) ?? []).toHaveLength(0);
    expect(src.match(/tableRead\(/g) ?? []).toHaveLength(0);
    expect(existsSync(resolve(srcRoot, 'adapters/commercial-owner-projection-sources.ts'))).toBe(false);
    expect(existsSync(resolve(srcRoot, 'adapters/followup-source-sql.ts'))).toBe(false);
    expect(commercialSrc).not.toMatch(/^  (commerce_customer_notifications|customer_followups): "SELECT /m);
  });

  test('r3 cross-file aliases stay retired with the sales commercial projection (lane 400)', () => {
    for (const key of ['commerce_customer_notifications', 'customer_followups'] as const) {
      expect(commercialSrc).not.toContain(`${key}: tableRead(`);
      expect(src).not.toContain(`commercialOwnerProjectionSources.${key}`);
    }
    expect(existsSync(resolve(srcRoot, 'public/commercial-owner-projection-sources.ts'))).toBe(false);
  });

  test('source locks stay independent and untouched', () => {
    const followup = readFileSync(resolve(srcRoot, 'adapters/followup-purchases.ts'), 'utf8');
    const pricing = readFileSync(resolve(srcRoot, 'adapters/pricing-purchases.ts'), 'utf8');
    const obligations = readFileSync(resolve(srcRoot, 'adapters/package-obligations.ts'), 'utf8');
    expect(followup).not.toContain("LOCK TABLE customer_followups,customer_followup_events IN SHARE ROW EXCLUSIVE MODE");
    expect(pricing).not.toContain("LOCK TABLE sales_price_lists,sales_price_list_items IN SHARE ROW EXCLUSIVE MODE");
    expect(obligations).toContain("'sales_lock_package_obligations'");
    expect(src).not.toMatch(/LOCK TABLE|FOR UPDATE|FOR SHARE/i);
  });
});

describe('Sales read-tail r15 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r15 BEFORE=73 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(73);
  });
});
