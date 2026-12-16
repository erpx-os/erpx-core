import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Next-largest prod consumers by distinct deletable const count (1, 1, 1;
// tie broken by occurrences 2, 2, 2 then lines 20, 16, 15, bytes 2641, 1278,
// 1284; manufacturing-posting-setup-sources edges pos-startup-sources 1264
// bytes at 15 lines; lane512 files native-replay-probe,
// count-record-purchases, attachments-operational-facts excluded;
// kept-category-only consumers excluded: INVENTORY_RD_WORKFLOW_DOCUMENT_*,
// count guards plus countFileSourceGuardKind, INVENTORY_LOCK_COUNT_SOURCE_*
// plus INVENTORY_RD_COUNT_MARKED_EXISTS, transit/calendar kinds, bridge
// functions). Only the deletable consts in each selected consumer are
// literalized. INVENTORY_RD_POS_STARTUP_INVENTORY_STATE was literalized in
// pos-startup-sources.ts and deleted from the bridge in lane522.
const LITERALIZED: [string, string[]][] = [
  ['quality-count-purchases.ts', [
    'inventory_rd_quality_count_source',
  ]],
  ['commerce-attachment-sources.ts', [
    'inventory_rd_commerce_attachment_stock_image',
  ]],
  ['manufacturing-posting-setup-sources.ts', [
    'inventory_rd_pos_startup_inventory_state',
  ]],
];
const DELETED_CONSTS = [
  'INVENTORY_RD_QUALITY_COUNT_SOURCE',
  'INVENTORY_RD_COMMERCE_ATTACHMENT_STOCK_IMAGE',
];

describe('lane516 inventory kind literalization pins', () => {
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

  test('the two fully migrated bridge exports are deleted; final exports deleted in lane581', () => {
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
