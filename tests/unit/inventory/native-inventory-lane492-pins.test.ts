import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Next-largest pure deletable consumers by distinct const count (3, 3, 3;
// kept-category consumers excluded: workflow-document consts, count guards
// plus countFileSourceGuardKind, LOCK_COUNT_SOURCE_RECEIPTS, transit kinds;
// COUNT_MARKED_EXISTS and the count-source inventory locks are still
// imported by the initial/service count-source files).
const LITERALIZED: [string, string[]][] = [
  ['pos-package-obligations.ts', [
    'inventory_lock_pos_package_obligations',
    'inventory_rd_pos_package_reservations',
    'inventory_rd_pos_package_facts',
  ]],
  ['landed-cost-attachment-purchases.ts', [
    'inventory_rd_landed_attachment_image',
    'inventory_rd_landed_attachment_file_scope',
    'inventory_guard_landed_attachment_source',
  ]],
  ['sales-package-obligations.ts', [
    'inventory_lock_sales_package_obligations',
    'inventory_rd_sales_package_obligations_sales',
    'inventory_rd_sales_package_obligations_ecommerce',
  ]],
];
const DELETED_CONSTS = LITERALIZED.flatMap(([, literals]) => literals.map((literal) => literal.toUpperCase()));

describe('lane492 inventory kind literalization pins', () => {
  test('selected consumers carry literals, not bridge consts', () => {
    for (const [file, literals] of LITERALIZED) {
      const text = adapter(file);
      for (const literal of literals) {
        expect(text, file).toContain(`'${literal}'`);
        expect(text, file).not.toContain(literal.toUpperCase());
      }
      expect(text, file).toContain("from './native-inventory-read'");
    }
  });

  test('the nine bridge exports are deleted; final exports deleted in lane581', () => {
    const bridge = adapter('native-inventory-read.ts');
    for (const name of DELETED_CONSTS) expect(bridge, name).not.toContain(name);
    for (const name of [
      'INVENTORY_RD_WORKFLOW_DOCUMENT_STOCK_COUNT',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_TRANSFER',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER',
    ]) expect(bridge, name).not.toContain(name);
    for (const name of [
      'INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS',
      'INVENTORY_RD_COUNT_MARKED_EXISTS',
    ]) expect(bridge, name).not.toContain(name);
  });

  test('no prod adapter namespace-imports or dynamically imports the bridge', () => {
    for (const entry of readdirSync(resolve(srcRoot, 'adapters'))) {
      if (!entry.endsWith('.ts')) continue;
      const text = adapter(entry);
      expect(text, entry).not.toMatch(/import\s+\*\s+as\s+\w+\s+from\s+['"][^'"]*native-inventory-read['"]/);
      expect(text, entry).not.toMatch(/import\(\s*['"][^'"]*native-inventory-read['"]\s*\)/);
    }
  });
});
