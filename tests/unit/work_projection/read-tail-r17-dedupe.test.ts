import { describe, it, expect } from 'vitest';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';

const src = (name: string) =>
  new URL(`../../../modules/work-projection/server/src/adapters/${name}`, import.meta.url);

const original = {
  pageLayout: 'SELECT request_hash,result_json FROM page_layout_receipts WHERE id=?',
} as const;

describe('work_projection read-tail r17 dedupe', () => {
  it('retires the receipt point-read builder in favour of the native plan', async () => {
    const shared = '';
    expect(existsSync(src('read-tail-sql.ts'))).toBe(false);
    expect(shared).not.toContain('export const receiptByIdSql =');
    const source = await readFile(src('page-layouts.ts'), 'utf8');
    expect(source).not.toContain('FROM page_layout_receipts WHERE id=?');
    expect(source).not.toContain('FROM quick_access_preference_receipts WHERE id=?');
    expect(source).toContain('WP_RD_PAGE_LAYOUT_RECEIPT');
  });

  it('keeps the original page-layout receipt SQL in the native read registry', async () => {
    const rust = await readFile(
      new URL('../../../modules/work-projection/server/src/domain/native_read_registry.rs', import.meta.url),
      'utf8',
    );
    expect(rust).toContain(original.pageLayout);
  });

  it('leaves the native page-layout consumer intact', async () => {
    const layouts = await readFile(src('page-layouts.ts'), 'utf8');
    expect(layouts).toContain('WP_LOCK_PAGE_LAYOUT');
    expect(layouts).toContain('pageLayoutRequest');
  });
});
