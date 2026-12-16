import { describe, expect, test } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { packageSourceProjection } from '../../../modules/commercial/server/src/adapters/commercial-read-tail-r11-sources';

const src = (name: string) => readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters', name), 'utf8');
const company = 'scope.company_id';
const now = 'scope.now';

describe('Commercial read-tail r11 retained capability-source projection', () => {
  test('the builder reproduces both source projections byte-for-byte', () => {
    expect(packageSourceProjection('company_package_grants', company, `starts_at<=${now} AND state<>'inactive'`)).toBe(
      `SELECT package_id,package_version FROM company_package_grants WHERE company_id=${company} AND starts_at<=${now} AND state<>'inactive'`,
    );
    expect(packageSourceProjection('company_package_history_rights', company, `retained_at<=${now}
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''`)).toBe(
      `SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=${company} AND retained_at<=${now}
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''`,
    );
  });

  test('the r27 head is the only local SELECT and the predicate composes it', () => {
    expect(src('commercial-read-tail-r11-sources.ts')).toContain('packageSourceSelect("package_id,package_version"');
    expect(src('commercial-read-tail-r27-sources.ts').match(/SELECT /g)).toHaveLength(1);
    const consumer = src('purchased-capability-sql.ts');
    expect(consumer.match(/packageSourceProjection\(/g)).toHaveLength(2);
    expect(consumer).toContain('UNION ${packageSourceProjection(');
    expect(consumer).not.toContain('SELECT package_id,package_version FROM');
  });
});
