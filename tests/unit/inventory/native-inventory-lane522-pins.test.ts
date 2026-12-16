import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Next-largest prod consumers by distinct deletable const count (1, 1, 1;
// tie broken by occurrences 2, 2, 2 then lines 15, 11, 9, bytes 1264, 1000,
// 573; commerce-entrypoint-facts.ts at 5 lines, 429 bytes holds the last
// deletable const INVENTORY_RD_COMMERCE_LOT_RECORDS and defers to a later
// lane; lane516 files quality-count-purchases,
// commerce-attachment-sources, manufacturing-posting-setup-sources
// excluded; kept-category-only consumers excluded:
// INVENTORY_RD_WORKFLOW_DOCUMENT_*, count guards plus
// countFileSourceGuardKind, INVENTORY_LOCK_COUNT_SOURCE_* plus
// INVENTORY_RD_COUNT_MARKED_EXISTS, transit/calendar kinds, bridge
// functions). Only the deletable consts in each selected consumer are
// literalized. INVENTORY_RD_COMMERCE_LOT_RECORDS was literalized in
// commerce-entrypoint-facts.ts and deleted from the bridge in lane525.
const LITERALIZED: [string, string[]][] = [
  ['pos-startup-sources.ts', [
    'inventory_rd_pos_startup_inventory_state',
  ]],
  ['quality-product-entry.ts', [
    'inventory_rd_quality_product_entry',
  ]],
  ['native-count-status.ts', [
    'inventory_rd_count_status',
  ]],
];
const DELETED_CONSTS = [
  'INVENTORY_RD_POS_STARTUP_INVENTORY_STATE',
  'INVENTORY_RD_QUALITY_PRODUCT_ENTRY',
  'INVENTORY_RD_COUNT_STATUS',
];

describe('lane522 inventory kind literalization pins', () => {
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

  test('the three fully migrated bridge exports are deleted; final exports deleted in lane581', () => {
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
