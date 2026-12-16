import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const repoFile = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(repoFile(p), 'utf8');
const checkedIn = loadNativeApiPaths(repoFile('scripts/local/native-api-paths.json'));

const combos = [
  ['GET', 'people/access'],
  ['GET', 'people/access/tree'],
  ['GET', 'people/access/entries'],
  ['GET', 'people/access/objects/{id}'],
  ['GET', 'people/access/compare'],
  ['GET', 'people/access/management'],
] as const;

// Built from the combos (leave-admin precedent) so unrelated checked-in
// platform entries cannot break this owner test.
const environment = {
  ERPX_DEV_NATIVE_PATHS: holdingHosts
    .flatMap(({ hostname, holdingSlug }) =>
      combos.map(
        ([method, path]) =>
          `${hostname}|${method}|/api/v1/holdings/${holdingSlug}/${path}`,
      ),
    )
    .join(','),
  ERPX_DEV_NATIVE_REWRITES: '/people/access/management=/iam/user-management',
};

describe('people-access catch-all route-gone (native-owned)', () => {
  it('deletes the TS catch-all handler, the sole app consumer, and the package export', () => {
    for (const file of [
      'products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/people/access/[[...path]]/route.ts',
      'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/access/[[...path]]/route.ts',
    ])
      expect(existsSync(repoFile(file)), file).toBe(false);
    const pkg = JSON.parse(read('products/people/ui/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(
      pkg.exports?.[
        './routes/api/v1/holdings/[holdingSlug]/people/access/[[...path]]/route'
      ],
    ).toBeUndefined();
  });

  it('pins every GET subpath including the management alias on every public holding host', () => {
    for (const [method, path] of combos)
      expect(checkedIn.holdingPaths, `${method} ${path}`).toContainEqual({ method, path });
    expect(checkedIn.rewrites ?? []).toContain(
      '/people/access/management=/iam/user-management',
    );
    for (const { hostname, holdingSlug } of holdingHosts) {
      for (const [method, path] of combos) {
        const url = `/api/v1/holdings/${holdingSlug}/${path.replace('{id}', 'person:p-1')}`;
        expect(nativeApiPath(environment, url, hostname, method), `${method} ${url}`).toBe(
          true,
        );
        expect(nativeApiPath(environment, url, hostname, 'POST'), `${method} ${url}`).toBe(
          false,
        );
        expect(nativeApiPath(environment, url, 'unregistered.example.test', method)).toBe(
          false,
        );
      }
    }
    const [first, second] = holdingHosts;
    if (!first || !second) throw new Error('two holding hosts required');
    expect(
      nativeApiPath(
        environment,
        `/api/v1/holdings/${first.holdingSlug}/people/access`,
        second.hostname,
        'GET',
      ),
    ).toBe(false);
  });

  it('keeps the exact native owner routes and the composition mount', () => {
    const http = read(
      'modules/people-payroll/server/src/adapters/native_r3_people_access/http.rs',
    );
    for (const route of [
      '"/api/v1/holdings/{holding_slug}/people/access"',
      '"/api/v1/holdings/{holding_slug}/people/access/tree"',
      '"/api/v1/holdings/{holding_slug}/people/access/entries"',
      '"/api/v1/holdings/{holding_slug}/people/access/objects/{id}"',
      '"/api/v1/holdings/{holding_slug}/people/access/compare"',
      '"/api/v1/holdings/{holding_slug}/people/access/{*path}"',
    ])
      expect(http, route).toContain(route);
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain('native_r3_people_access');
    expect(composition).toContain('PeopleAccessData::bind');
  });

  it('pins owner dispatch parity against the retained TS contract', () => {
    const domain = read(
      'modules/people-payroll/server/src/adapters/native_r3_people_access/domain.rs',
    );
    for (const key of [
      'ACCESS_OBJECT_NOT_FOUND',
      'People access resource not found.',
      'INVALID_CURSOR',
      'COMPARISON_LIMIT',
      'COMPARISON_CONTEXT',
      'PERMISSION_REQUIRED',
      'assemble_access_data',
    ])
      expect(domain, key).toContain(key);
    const postgres = read(
      'modules/people-payroll/server/src/adapters/native_r3_people_access/postgres.rs',
    );
    expect(postgres).toContain('hr_people');
    expect(postgres).toContain('hr_engagements');
    expect(postgres).toContain('SQL_PEOPLE_ACCESS_IDENTITIES');
    expect(postgres).toContain('SQL_PEOPLE_ACCESS_HIERARCHIES');
    const application = read(
      'modules/people-payroll/server/src/adapters/native_r3_people_access/application.rs',
    );
    expect(application).toContain('PgPeopleAccessDataPort');
    expect(application).toContain('PeopleAccessOverviewRead');
    expect(application).toContain('PeopleAccessNodesRead');
  });
});
