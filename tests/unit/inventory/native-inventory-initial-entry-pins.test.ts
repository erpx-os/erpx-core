import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

const LITERALIZED: [string, string, string][] = [
  ['initial-physical-stock-count.ts', 'inventory_rd_initial_entry_initial_history', 'inventory_rd_initial_entry_initial_new'],
  ['manufacturing-initial-physical-stock-count.ts', 'inventory_rd_initial_entry_manufacturing_history', 'inventory_rd_initial_entry_manufacturing_new'],
  ['pos-initial-physical-stock-count.ts', 'inventory_rd_initial_entry_pos_history', 'inventory_rd_initial_entry_pos_new'],
];
const DELETED_CONSTS = LITERALIZED.flatMap(([, history, created]) => [history.toUpperCase(), created.toUpperCase()]);

describe('lane473 initial-entry kind literalization pins', () => {
  test('the three largest const consumers carry literals, not bridge consts', () => {
    for (const [file, history, created] of LITERALIZED) {
      const text = adapter(file);
      expect(text, file).toContain(`'${history}'`);
      expect(text, file).toContain(`'${created}'`);
      expect(text, file).not.toContain(history.toUpperCase());
      expect(text, file).not.toContain(created.toUpperCase());
      expect(text, file).toContain("nativeInventoryReadFirst} from './native-inventory-read'");
    }
  });

  test('the six bridge exports are deleted; final exports deleted in lane581 (service retired in lane476)', () => {
    const bridge = adapter('native-inventory-read.ts');
    for (const name of DELETED_CONSTS) expect(bridge, name).not.toContain(name);
    for (const name of [
      'INVENTORY_RD_WORKFLOW_DOCUMENT_STOCK_COUNT',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_TRANSFER',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT',
      'INVENTORY_RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER',
    ]) expect(bridge, name).not.toContain(name);
    expect(bridge, 'INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS').not.toContain('INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS');
    const service = adapter('service-initial-physical-stock-count.ts');
    expect(service).toContain("'inventory_rd_initial_entry_service_history'");
    expect(service).toContain("'inventory_rd_initial_entry_service_new'");
    expect(service).not.toContain('INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY');
    expect(bridge).not.toContain('INVENTORY_RD_INITIAL_ENTRY_SERVICE_HISTORY');
    expect(bridge).not.toContain('INVENTORY_RD_INITIAL_ENTRY_SERVICE_NEW');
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
