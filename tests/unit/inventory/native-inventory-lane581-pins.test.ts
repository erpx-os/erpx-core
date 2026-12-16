import { describe, expect, test } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/inventory/server/src');
const adapter = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

// Final cutover: the last two multi-consumer bridge exports are literalized
// in every prod consumer (path-resolved census: LOCK_COUNT_SOURCE_RECEIPTS
// in initial/pos/manufacturing/service count-source files,
// RD_COUNT_MARKED_EXISTS in initial + service) and deleted. The legacy
// transit-writer support imports neither const.
const LITERALIZED: [string, string[]][] = [
  ['initial-physical-stock-count-source.ts', [
    'inventory_rd_count_marked_exists',
    'inventory_lock_count_source_receipts',
  ]],
  ['service-initial-physical-stock-count-source.ts', [
    'inventory_rd_count_marked_exists',
    'inventory_lock_count_source_receipts',
  ]],
  ['pos-initial-physical-stock-count-source.ts', [
    'inventory_lock_count_source_receipts',
  ]],
  ['manufacturing-initial-physical-stock-count-source.ts', [
    'inventory_lock_count_source_receipts',
  ]],
];
const DELETED_CONSTS = [
  'INVENTORY_LOCK_COUNT_SOURCE_RECEIPTS',
  'INVENTORY_RD_COUNT_MARKED_EXISTS',
];

describe('lane581 inventory kind literalization pins', () => {
  test('all prod consumers carry literals, not bridge consts', () => {
    for (const [file, literals] of LITERALIZED) {
      const text = adapter(file);
      for (const literal of literals) {
        expect(text, file).toContain(`'${literal}'`);
        expect(text, file).not.toContain(literal.toUpperCase());
      }
      expect(text, file).toContain("from './native-inventory-read'");
    }
  });

  test('the last two bridge const exports are deleted', () => {
    const bridge = adapter('native-inventory-read.ts');
    for (const name of DELETED_CONSTS) expect(bridge, name).not.toContain(name);
    expect(bridge).not.toContain('export const INVENTORY_');
  });

  test('legacy transit-writer support imports neither deleted const', () => {
    const legacy = readFileSync(resolve(__dirname, '../../../tests/support/inventory/legacy-transit-writer.ts'), 'utf8');
    for (const name of DELETED_CONSTS) expect(legacy, name).not.toContain(name);
  });

  test('workflow-document dispatch barrel is untouched', () => {
    const dispatch = adapter('workflow-document-sources.ts');
    expect(dispatch).toContain('export function workflowDocument(');
    expect(dispatch).toContain('export function workflowDocumentPage(');
    expect(dispatch).toContain("'inventory_rd_workflow_document_stock_count'");
    expect(dispatch).toContain("'inventory_rd_workflow_document_page_transfer'");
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
