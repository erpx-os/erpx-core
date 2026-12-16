import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Only deletable const left after lane522 (26 of 27 exports kept). Next-largest
// prod consumers by distinct deletable const count, excluding lane522 files
// pos-startup-sources, quality-product-entry, native-count-status and
// kept-category-only consumers (count-attachment-purchases count guards,
// inventory-transit transit kinds, workflow-document-sources workflow kinds):
// commerce-entrypoint-facts.ts (1 distinct, 2 occurrences, 5 lines, 429 bytes
// at census; lane522 4th-ranked deferral). Kept categories:
// INVENTORY_RD_WORKFLOW_DOCUMENT_*, count guards plus countFileSourceGuardKind,
// INVENTORY_LOCK_COUNT_SOURCE_* plus INVENTORY_RD_COUNT_MARKED_EXISTS,
// transit/calendar kinds, bridge functions. Only the deletable const in the
// selected consumer is literalized.
const LITERALIZED: [string, string[]][] = [
  ['commerce-entrypoint-facts.ts', [
    'inventory_rd_commerce_lot_records',
  ]],
];
const DELETED_CONSTS = [
  'INVENTORY_RD_COMMERCE_LOT_RECORDS',
];

describe('lane525 inventory kind literalization pins', () => {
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

  test('the fully migrated bridge export is deleted; final exports deleted in lane581', () => {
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
