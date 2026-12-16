import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { packageSourceProbe } from '../../../modules/commercial/server/src/adapters/commercial-read-tail-r10-sources';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const literal = (v: string) => `'${v.replaceAll("'", "''")}'`;

describe('Commercial read-tail r10 retained capability-source EXISTS builder', () => {
  test('the builder reproduces the capability-source probe byte-for-byte', () => {
    const where = `purchase.company_id=scope.company_id AND purchase.package_id=${literal('support.tickets')} AND purchase.package_version`;
    expect(packageSourceProbe('company_package_grants', 'purchase', where, '=3', ` AND scope.now>=0 AND state='active'`)).toBe(
      `EXISTS(SELECT 1 FROM company_package_grants purchase WHERE ${where}=3 AND scope.now>=0 AND state='active')`,
    );
  });

  test('only the cross-owner capability predicate still composes package sources', () => {
    const consumer = src('purchased-capability-sql.ts');
    expect(consumer.match(/packageSourceProbe\(/g)).toHaveLength(4);
    expect(consumer).toContain('packageSourceProjection');
    expect(consumer).not.toMatch(/LOCK\s+TABLE|FOR\s+UPDATE|FOR\s+SHARE|pg_advisory/i);
    expect(src('purchased-capability-sql.ts')).not.toContain('FROM purchase_scope');
  });
});
