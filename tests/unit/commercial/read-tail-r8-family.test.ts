import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const rust = () => src('../public/native_read.rs');

describe('Commercial read-tail r8 grant reads retirement', () => {
  test('the Company-scoped grant reads are native owner kinds', () => {
    expect(() => src('commercial-read-tail-r8-sources.ts')).toThrow();
    const grants = src('package-grants.ts');
    for (const kind of [
      'package-grants.current-grant',
      'package-grants.company-grants',
      'package-grants.company-grants-for-share',
    ]) expect(grants).toContain(kind);
    expect(grants).not.toContain('COMMERCIAL_RD_GRANT_HISTORY'); // history-rights read retired with its TS caller; Rust owns the kind
    expect(grants).not.toContain('companyScopedStarSql');
    expect(grants).not.toContain('SELECT * FROM company_package_grants');
  });

  test('the native plans keep the ordering and the caller-owned share lock', () => {
    const owner = rust();
    expect(owner).toContain('"SELECT * FROM company_package_grants WHERE company_id=? AND package_id=?"');
    expect(owner).toContain('"SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id"');
    expect(owner).toContain('"SELECT * FROM company_package_grants WHERE company_id=? ORDER BY package_id FOR SHARE"');
    expect(owner).toContain('"SELECT * FROM company_package_history_rights WHERE company_id=? ORDER BY package_id,package_version"');
  });
});
