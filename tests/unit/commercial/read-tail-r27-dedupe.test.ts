import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { packageSourceSelect } from '../../../modules/commercial/server/src/adapters/commercial-read-tail-r27-sources';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');

describe('Commercial read-tail r27 retained package-source head', () => {
  test('the single SELECT head stays byte-identical for the capability predicate', () => {
    expect(packageSourceSelect('package_id,package_version', 'company_package_grants', ' WHERE company_id=?')).toBe(
      'SELECT package_id,package_version FROM company_package_grants WHERE company_id=?',
    );
    expect(src('commercial-read-tail-r27-sources.ts').match(/SELECT /g)).toHaveLength(1);
    expect(src('commercial-read-tail-r11-sources.ts')).toContain('packageSourceSelect("package_id,package_version"');
    expect(src('commercial-read-tail-r10-sources.ts')).toContain('export function packageSourceProbe');
  });

  test('the purchase boundary no longer owns a SELECT shell', () => {
    const boundary = readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/public/purchase-boundary-client.ts'), 'utf8');
    expect(boundary).not.toContain('purchaseScopeRead');
    expect(boundary).not.toContain('purchaseObservationAgg');
    expect(boundary).toContain("nativeCommercialOwnerDynamic('purchase.assertion-eval'");
    expect(boundary).not.toContain('plans.fragments.purchaseAssertion');
    expect(boundary).toContain("nativeOwnerStatement('purchase.assertion'");
    expect(boundary).not.toMatch(/SELECT pg_advisory_xact_lock|SELECT package_id FROM company_package_grants|SELECT company_id,package_id FROM company_package_grants/);
  });
});
