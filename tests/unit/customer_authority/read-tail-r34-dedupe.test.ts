import { describe, expect, test } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const srcRoot = resolve(__dirname, '../../../modules/customer-authority/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

describe('Customer Authority read-tail r34 binding source core family', () => {
  test('retired TS fragment is absent and the native owner plan carries the SQL', () => {
    expect(existsSync(resolve(srcRoot, 'adapters', 'customer-authority-read-tail-r34-sources.ts'))).toBe(false);
    const owner = src('owner_read_sql.rs');
    expect(owner).toContain('SQL_RD_PORTAL_BINDING_SCOPE');
    expect(owner).toContain('SQL_RD_PORTAL_PURCHASE_SOURCE');
    expect(owner).toContain('SQL_RD_PACKAGE_OBLIGATION_FACTS');
    expect(owner).toContain('UNION ALL');
  });
});
