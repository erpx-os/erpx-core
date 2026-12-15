import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Lands in the hospitality-tax-documents deletion commit (companion
// .scratch/dev/lanes/r48w07/REPORT.md; texts .scratch/dev/lanes/r49w08/):
// GET /api/v1/holdings/{holdingSlug}/hospitality-tax-documents is
// native-owned in Rust (finance owner router R3, composition-mounted
// via hospitality_tax_r3); the TS handler and both app re-exports are
// gone. The owner router registers GET+POST, but the GET-only
// composition shim (GetOnlyHospitalityTaxBackend) fails POST closed
// 503 FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE and no POST
// gateway pin exists until D1 is settled. Fails pre-land by
// construction: handler/shims still present, GET pin absent, shim
// and mount absent. Unit assertions pin the shim code string; the
// live 503 status is the lead parity probe, not this file.
// Lead: copy to tests/unit/finance/hospitality-tax-documents-route-gone.test.ts

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const gone = [
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/hospitality-tax-documents/route.ts',
  'apps/pms/src/app/api/v1/holdings/[holdingSlug]/hospitality-tax-documents/route.ts',
  'apps/finance/src/app/api/v1/holdings/[holdingSlug]/hospitality-tax-documents/route.ts',
];

describe('hospitality-tax-documents route is retired native', () => {
  it('deletes the workplace handler and both app re-exports', () => {
    for (const file of gone) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('removes the dangling workplace package export', () => {
    const pkg = JSON.parse(read('platform/workplace/package.json')) as {
      exports: Record<string, string>;
    };
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/v1/holdings/[holdingSlug]/hospitality-tax-documents/route',
    );
    expect(read('platform/workplace/package.json')).not.toContain(
      'hospitality-tax-documents/route',
    );
  });

  it('pins native GET hospitality-tax-documents exactly once, with no POST pin or prefix', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
      holdingPrefixes: string[];
    };
    expect(config.holdingPaths.filter((entry) => entry.path === 'hospitality-tax-documents'))
      .toEqual([{ method: 'GET', path: 'hospitality-tax-documents' }]);
    expect(config.holdingPrefixes.filter((prefix) => prefix.includes('hospitality-tax-documents')))
      .toEqual([]);
  });

  it('mounts the owner router once behind the GET-only POST-503 shim', () => {
    const domain = read('modules/finance/server/src/domain/native_r3_hospitality_tax_documents.rs');
    expect(domain).toContain('pub const ROUTE_PATH');
    expect(domain).toContain('"/api/v1/holdings/{holding_slug}/hospitality-tax-documents"');
    const http = read('modules/finance/server/src/adapters/hospitality_tax_documents_http.rs');
    expect(http).toContain('get(tax_document_view_handler).post(tax_document_command_handler)');
    const r3 = read('modules/finance/server/src/adapters/native_r3_hospitality_tax_documents.rs');
    expect(r3).toContain('pub fn hospitality_tax_documents_router_r3(');
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts.split('hospitality_tax_r3::mount(')).toHaveLength(2);
    const shim = read('platform/composition/src/hospitality_tax_r3.rs');
    expect(shim).toContain('struct GetOnlyHospitalityTaxBackend');
    expect(shim).toContain('FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE');
    expect(shim).toContain('tax_document_command');
    expect(shim).toContain('Err(unavailable())');
  });

  it('keeps the retained finance TS stack and Front tax-documents branch', () => {
    for (const file of [
      'modules/finance/server/src/public/hospitality-tax-documents.ts',
      'modules/finance/server/src/adapters/hospitality-tax-documents.ts',
      'modules/finance/server/src/application/hospitality-tax-documents.ts',
      'modules/finance/server/src/domain/hospitality-tax-documents.ts',
      'tests/unit/finance/finance-hospitality-tax-services.test.ts',
    ]) expect(existsSync(resolve(root, file)), file).toBe(true);
    const front = read('platform/workplace/src/routes/api/v1/front/[holdingSlug]/[companySlug]/[app]/[[...path]]/route.ts');
    expect(front).toContain('frontTaxDocumentView');
    expect(front).toContain("'tax-documents'");
  });
});
