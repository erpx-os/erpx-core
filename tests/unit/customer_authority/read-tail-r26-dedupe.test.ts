import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Customer Authority read-tail r26 binding/order row projection family', () => {
  test('retired TS fragment is absent and the native owner plan carries the SQL', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r26-sources.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('SQL_RD_ACCESS_ROWS');
    expect(owner).toContain('SQL_RD_ACCESS_BINDING');
    expect(owner).toContain('o.number,o.state order_state');
  });
});
