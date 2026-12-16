import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const domain = () => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/domain/owner_read.rs'), 'utf8');

describe('Commercial read-tail r14 scoped-head retirement', () => {
  test('every scoped renderer is deleted', () => {
    for (const file of [
      'commercial-read-tail-r4-sources.ts',
      'commercial-read-tail-r5-sources.ts',
      'commercial-read-tail-r7-sources.ts',
      'commercial-read-tail-r8-sources.ts',
      'commercial-read-tail-r9-sources.ts',
      'commercial-read-tail-r13-sources.ts',
      'commercial-read-tail-r14-sources.ts',
      'commercial-read-tail-r26-sources.ts',
    ]) expect(() => src(file), file).toThrow();
  });

  test('every former call site names a native read kind instead', () => {
    const grants = src('package-grants.ts');
    for (const kind of [
      'package-grants.current-grant',
      'package-grants.grant-receipt',
      'package-grants.change-set-exists',
      'package-grants.change-set-receipt',
      'package-grants.company-grants',
      'package-grants.company-grants-for-share',
    ]) expect(grants).toContain(kind);
    expect(grants).not.toContain('COMMERCIAL_RD_GRANT_HISTORY'); // retired with its TS caller; Rust owns the kind
    expect(grants).not.toMatch(/SELECT \* FROM company_package_(grants|history_rights)/);
    expect(domain()).toContain('pub const COMPANY_GRANTS_SHARE');
    const owner = src('../public/native_read.rs');
    expect(owner).toContain('"SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id FOR SHARE"');
    expect(owner).toContain('"SELECT refreshed_at FROM billing_usage_snapshots WHERE holding_id=? AND month=? FOR UPDATE"');
  });
});
