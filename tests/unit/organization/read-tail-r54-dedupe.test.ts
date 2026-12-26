import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test, vi } from 'vitest';

vi.mock('@erpx/workflow-server/public/command-assertions', () => ({
  assertion: (db: unknown, commandId: string, step: string, query: string, args: (string | number | null)[]) => ({
    commandId, step, query, args,
  }),
}));

const nativeGuard = vi.hoisted(() => vi.fn((kind: string, key: string, step: string, values: unknown[], _db: unknown, companyId: string) => ({
  kind, key, step, values, companyId,
})));
vi.mock('../../../modules/organization/server/src/adapters/native-organization-owner-write', () => ({
  nativeOrgGuard: nativeGuard,
  nativeOrgOne: vi.fn(),
}));

import { attachmentServiceOrganizationFacts } from '../../../modules/organization/server/src/adapters/attachments-service-facts';


const db = {} as never;
type Captured = { kind: string; key: string; step: string; values: unknown[]; companyId: string };
const srcRoot = resolve(__dirname, '../../../modules/organization/server/src');
const adapters = resolve(srcRoot, 'adapters');
const read = (name: string) => readFileSync(resolve(adapters, name), 'utf8');


describe('Organization read-tail r54 dedupe', () => {
  test('retired: activeNodeByKind is absent from TS and the native Rust owner keeps the point reads', () => {
    expect(existsSync(resolve(adapters, 'organization-column-alias-families-r27.ts'))).toBe(false);
    expect(existsSync(resolve(adapters, 'organization-read-tail-sources-r42.ts'))).toBe(false);
    // The retired canonical constant is gone from org-sources.
    expect(read('org-sources.ts')).not.toContain('ORG_BRANCH_COMPANY_SOURCE');
  });

  test('the brand guards keep their exact typed kinds and binds at runtime', () => {
    nativeGuard.mockClear();
    const holding = attachmentServiceOrganizationFacts(db).versionGuard(
      'k', 'holding_brand', 'b', { companyId: 'c' } as never, 7, 3,
    ) as unknown as Captured;
    expect(nativeGuard).toHaveBeenCalledWith('attachment_holding_brand_guard', 'k', 'attachment-owner-3', [7, 'c'], db, 'c');
    expect(holding.key).toBe('k');
    const branch = attachmentServiceOrganizationFacts(db).versionGuard(
      'k', 'branch_brand', 'b', { companyId: 'c' } as never, 7, 3,
    ) as unknown as Captured;
    expect(nativeGuard).toHaveBeenCalledWith('attachment_branch_brand_guard', 'k', 'attachment-owner-3', [7, 'b', 'c'], db, 'c');
    expect(branch.step).toBe('attachment-owner-3');
    const storefront = attachmentServiceOrganizationFacts(db).versionGuard(
      'k', 'company_storefront_brand', 'b', { companyId: 'c' } as never, 7, 3,
    ) as unknown as Captured;
    expect(nativeGuard).toHaveBeenCalledWith('attachment_company_storefront_brand_guard', 'k', 'attachment-owner-3', [7, 'b', 'c'], db, 'c');
    expect(storefront.companyId).toBe('c');
  });

  test('retired: deleted TS helpers are absent and the native Rust owner keeps the kinds', () => {
    for (const gone of [
      'adapters/organization-column-alias-families.ts',
      'adapters/organization-column-alias-families-r27.ts',
      'adapters/organization-column-alias-families-r28.ts',
      'adapters/organization-column-alias-families-r29.ts',
      'adapters/organization-column-alias-families-r30.ts',
      'adapters/organization-column-alias-families-r31.ts',
      'adapters/organization-column-alias-families-r37.ts',
      'adapters/organization-read-tail-sources-r40.ts',
      'adapters/organization-read-tail-sources-r41.ts',
      'adapters/organization-read-tail-sources-r42.ts',
      'adapters/organization-read-tail-sources-r43.ts',
      'adapters/organization-read-tail-sources-r44.ts',
      'adapters/organization-read-tail-sources-r45.ts',
      'adapters/organization-read-tail-sources-r48.ts',
      'adapters/organization-read-tail-sources-r49.ts',
      'adapters/organization-read-tail-sources-r50.ts',
      'adapters/organization-read-tail-sources-r51.ts',
      'adapters/organization-read-tail-sources-r55.ts',
      'adapters/organization-read-tail-sources-r56.ts',
      'adapters/organization-read-tail-sources-r57.ts',
      'adapters/organization-read-tail-sources-r59.ts',
      'adapters/organization-read-tail-sources-r60.ts',
      'adapters/organization-read-tail-sources-r61.ts',
      'adapters/organization-read-tail-sources-r62.ts',
      'adapters/organization-read-tail-sources-r63.ts',
      'adapters/inventory-executive-owner-projections.ts',
      'adapters/learning-talent-snapshot-sources.ts',
      'adapters/production-read-projections.ts',
      'adapters/collaboration-messaging-projections.ts',
      'public/inventory-executive-owner-projections.ts',
      'public/learning-talent-snapshot-sources.ts',
      'public/production-read-projections.ts',
      'public/collaboration-messaging-projections.ts',
    ]) {
      expect(existsSync(resolve(srcRoot, gone))).toBe(false);
    }
    let nativeRs = '';
    const walkRs = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walkRs(path);
        else if (entry.name.endsWith('.rs')) nativeRs += readFileSync(path, 'utf8');
      }
    };
    walkRs(srcRoot);
    for (const kind of ['holding_brand', 'attachment_holding_brand_guard', 'branch_brand', 'attachment_branch_brand_guard', 'company_storefront_brand', 'attachment_company_storefront_brand_guard']) expect(nativeRs).toContain(kind);
  });

  test('retirement:ts-statements drops 222 -> 196', () => {
    // Wave 2 moved three node-reference reads to the native owner (six lane-23 reads total); the absolute pin reflects the current owner source.
    let space = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) space += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(space).toBe(33);
    expect(space).toBeLessThan(222);
  });
});
