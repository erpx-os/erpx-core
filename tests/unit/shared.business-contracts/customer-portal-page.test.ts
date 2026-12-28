import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const gone = [
  'products/portal/ui/src/routes/customer-portal/[holdingSlug]/page.tsx',
  'products/portal/ui/src/routes/customer-portal/[holdingSlug]/tickets/page.tsx',
  'products/portal/ui/src/routes/customer-portal/enroll/page.tsx',
  'products/portal/ui/package.json',
  'apps/portal/src/app/customer-portal/[holdingSlug]/page.tsx',
  'apps/portal/src/app/customer-portal/[holdingSlug]/tickets/page.tsx',
  'apps/portal/src/app/customer-portal/enroll/page.tsx',
];

describe('customer portal page (Dioxus-owned)', () => {
  it('retires the TypeScript portal pages', () => {
    for (const file of gone) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps the Dioxus portal crate and launcher standalone entry', () => {
    expect(existsSync(resolve(root, 'products/portal/ui-dioxus/src/lib.rs'))).toBe(true);
    expect(readFileSync(resolve(root, 'apps/launcher/src/customer.rs'), 'utf8')).toContain(
      'pub fn CustomerStandalone',
    );
  });
});
