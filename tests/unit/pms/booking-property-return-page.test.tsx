import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const gone = [
  'products/booking/ui/src/routes/book/[holdingSlug]/[propertyId]/page.tsx',
  'products/booking/ui/src/routes/book/[holdingSlug]/page.tsx',
  'products/booking/ui/src/routes/book/[holdingSlug]/manage/page.tsx',
  'products/booking/ui/package.json',
  'apps/booking/src/app/book/[holdingSlug]/[propertyId]/page.tsx',
  'apps/booking/src/app/book/[holdingSlug]/page.tsx',
  'apps/booking/src/app/book/[holdingSlug]/manage/page.tsx',
];

describe('booking property page (Dioxus-owned)', () => {
  it('retires the TypeScript booking pages', () => {
    for (const file of gone) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps the Dioxus booking crate and launcher standalone entry', () => {
    expect(existsSync(resolve(root, 'products/booking/ui/src/lib.rs'))).toBe(true);
    expect(readFileSync(resolve(root, 'apps/launcher/src/booking.rs'), 'utf8')).toContain(
      'pub fn BookingStandalone',
    );
  });
});
