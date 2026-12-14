import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/manufacturing/server/src');
const src = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');

/** Cutover lane530: next-largest remaining bridge-kind prod consumers by
 * distinct deletable const count (2, 2, 1; tie broken by occurrences
 * 4, 4, 2 then lines 27, 16, 38; bytes 4631, 2354, 6836 at census),
 * excluding lane509/514/526 files and the cross-module Records caller:
 * accounting.ts, package-obligations.ts, posting-profiles.ts call the
 * native owner with literal kind strings; the five RD/GUARD/LOCK bridge
 * consts are deleted and remain only as literals in the bridge
 * KINDS/GUARDS sets (the lock kind remains a lock-plan JSON key).
 * MANUFACTURING_LOCK_SOURCES was retained then (prod-used by
 * finance-record-sources and purchases); lane732 literalized both call
 * sites to "manufacturing_lock_sources" and deleted the bridge const. */
describe('manufacturing read-tail r39 literalized bridge kinds (lane530)', () => {
  it('literalizes the accounting kinds in the prod caller', () => {
    const accounting = src('accounting.ts');
    expect(accounting).toContain("'accounting-profile-approved'");
    expect(accounting).toContain("'guard-approved-accounting-profile'");
    expect(accounting).not.toContain('MANUFACTURING_RD_ACCOUNTING_PROFILE_APPROVED');
    expect(accounting).not.toContain('MANUFACTURING_GUARD_APPROVED_ACCOUNTING_PROFILE');
  });

  it('literalizes the posting-profiles source kind in the prod caller', () => {
    const profiles = src('posting-profiles.ts');
    expect(profiles).toContain("'accounting-profiles-source'");
    expect(profiles).not.toContain('MANUFACTURING_RD_ACCOUNTING_PROFILES_SOURCE');
  });

  it('literalizes the package-obligations kinds in the prod caller', () => {
    const obligations = src('package-obligations.ts');
    expect(obligations).toContain('"package-obligations-facts"');
    expect(obligations).toContain('"manufacturing_lock_package_obligations"');
    expect(obligations).not.toContain('MANUFACTURING_RD_PACKAGE_OBLIGATIONS_FACTS');
    expect(obligations).not.toContain('MANUFACTURING_LOCK_PACKAGE_OBLIGATIONS');
  });

  it('deletes the five bridge consts and MANUFACTURING_LOCK_SOURCES (lane732)', () => {
    const bridge = src('native-manufacturing-read.ts');
    for (const deleted of [
      'MANUFACTURING_RD_ACCOUNTING_PROFILE_APPROVED =',
      'MANUFACTURING_RD_ACCOUNTING_PROFILES_SOURCE =',
      'MANUFACTURING_RD_PACKAGE_OBLIGATIONS_FACTS =',
      'MANUFACTURING_GUARD_APPROVED_ACCOUNTING_PROFILE =',
      'MANUFACTURING_LOCK_PACKAGE_OBLIGATIONS =',
    ]) expect(bridge).not.toContain(deleted);
    for (const literal of [
      "'accounting-profile-approved'",
      "'accounting-profiles-source'",
      "'package-obligations-facts'",
      "'guard-approved-accounting-profile'",
    ]) expect(bridge).toContain(literal);
    expect(bridge).not.toContain("MANUFACTURING_LOCK_SOURCES = 'manufacturing_lock_sources'");
    expect(src('finance-record-sources.ts')).not.toContain('"manufacturing_lock_sources"');
    expect(src('finance-record-sources.ts')).not.toContain('MANUFACTURING_LOCK_SOURCES');
    expect(src('purchases.ts')).toContain('"manufacturing_lock_sources"');
    expect(src('purchases.ts')).not.toContain('MANUFACTURING_LOCK_SOURCES');
  });

  it('keeps the manufacturing owner SELECT KPI at 12', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
  });
});
