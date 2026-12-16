import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const domain = () => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/domain/owner_read.rs'), 'utf8');

describe('Commercial read-tail r1 change-set existence probe retirement', () => {
  test('the fixed change-set probe is a native owner read kind', () => {
    expect(() => src('commercial-read-tail-r5-sources.ts')).toThrow();
    expect(domain()).toContain('pub const CHANGE_SET_EXISTS: &str = "package-grants.change-set-exists";');
    const grants = src('package-grants.ts');
    expect(grants).toContain("nativeCommercialOwnerRead('package-grants.change-set-exists')");
    expect(grants).not.toContain('SELECT 1 FROM company_package_change_sets');
    expect(() => src('company-package-lifecycle.ts')).toThrow();
    expect(domain()).toContain('pub const CHANGE_SET_EXISTS: &str = "package-grants.change-set-exists";');
  });

  test('the native plan registry owns the exact bytes and one bind', () => {
    const domainSource = domain();
    expect(domainSource).toContain('"package-grants.change-set-exists"');
    const rust = src('../public/native_read.rs');
    expect(rust).toContain('"SELECT 1 FROM company_package_change_sets WHERE id=?"');
    expect(rust).toContain('binds: &[BindField::EventId]');
  });
});
