import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Route-gone / pin / mount contract for the people catch-all
// (`/api/v1/holdings/{holdingSlug}/people/{...path}`) and the
// people/access sub-handler. Deletion turns green only with the lead
// bind: TS handlers deleted, Table A/B/D + lifecycle-extras mounts in
// native_lane_mounts, PDA people_*_admits arms, A1/A2/A6/A10 GET pins,
// and the directory-operations gateway rewrite to technology/directory.

const HANDLERS = [
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
  'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
  'apps/learn/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
  'apps/projects/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
  'products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/people/access/[[...path]]/route.ts',
  'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/access/[[...path]]/route.ts',
];

const repoFile = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
const read = (p: string) => readFileSync(repoFile(p), 'utf8');
const checkedIn = loadNativeApiPaths(repoFile('scripts/local/native-api-paths.json'));
const environment = {
  ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(checkedIn, holdingHosts).paths,
  ERPX_DEV_NATIVE_REWRITES: (checkedIn.rewrites ?? []).join(','),
};

describe('people catch-all route-gone (native-mounted)', () => {
  it('deletes the TS catch-all + access handlers, app consumers, and package exports', () => {
    for (const file of HANDLERS) expect(existsSync(repoFile(file)), file).toBe(false);
    const workplace = JSON.parse(read('platform/workplace/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(
      workplace.exports?.[
        './routes/api/v1/holdings/[holdingSlug]/people/[...path]/route'
      ],
    ).toBeUndefined();
    const peopleUi = JSON.parse(read('products/people/ui/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(
      peopleUi.exports?.[
        './routes/api/v1/holdings/[holdingSlug]/people/access/[[...path]]/route'
      ],
    ).toBeUndefined();
  });

  it('pins A1/A2/A6/A10 GETs and the directory-operations rewrite on every holding host', () => {
    for (const pin of [
      { method: 'GET', path: 'people/payroll/posting-prerequisites' },
      { method: 'GET', path: 'people/payroll/runs/{id}/final-pay-cancellation' },
      { method: 'GET', path: 'people/lifecycle' },
      { method: 'GET', path: 'people/organization/readiness' },
    ])
      expect(checkedIn.holdingPaths, JSON.stringify(pin)).toContainEqual(pin);
    expect(checkedIn.rewrites ?? []).toContain(
      '/people/directory-operations=/technology/directory',
    );
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/people`;
      expect(nativeApiPath(environment, `${base}/lifecycle`, hostname, 'GET'), `${hostname} GET lifecycle`).toBe(true);
      expect(nativeApiPath(environment, `${base}/organization/readiness`, hostname, 'GET'), `${hostname} GET organization/readiness`).toBe(true);
      expect(nativeApiPath(environment, `${base}/payroll/posting-prerequisites`, hostname, 'GET'), `${hostname} GET posting-prerequisites`).toBe(true);
      expect(nativeApiPath(environment, `${base}/payroll/runs/r1/final-pay-cancellation`, hostname, 'GET'), `${hostname} GET final-pay-cancellation`).toBe(true);
      expect(nativeApiPath(environment, `${base}/directory-operations/refresh`, hostname, 'POST'), `${hostname} POST directory-operations/refresh`).toBe(true);
      expect(nativeApiPath(environment, `${base}/directory-operations/fields/sync`, hostname, 'POST'), `${hostname} POST directory-operations/fields/sync`).toBe(true);
      // GET-only pins stay closed to POST; unported families stay unpinned.
      expect(nativeApiPath(environment, `${base}/lifecycle`, hostname, 'POST'), `${hostname} POST lifecycle`).toBe(false);
      expect(nativeApiPath(environment, `${base}/ai/sessions`, hostname, 'GET'), `${hostname} GET ai/sessions`).toBe(false);
      expect(nativeApiPath(environment, `${base}/lifecycle`, 'unregistered.example.test', 'GET')).toBe(false);
    }
    const [first, second] = holdingHosts;
    if (!first || !second) throw new Error('two holding hosts required');
    expect(
      nativeApiPath(environment, `/api/v1/holdings/${first.holdingSlug}/people/lifecycle`, second.hostname, 'GET'),
    ).toBe(false);
  });

  it('keeps the native mounts and PDA admission arms in composition', () => {
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts).toContain('mount_people_lifecycle_read(');
    expect(mounts).toContain('mount_people_org_readiness(');
    expect(mounts).toContain('mount_payroll_posting_prerequisites(');
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('people_lifecycle_read_admits(');
    expect(pda).toContain('people_organization_readiness_admits(');
    expect(pda).toContain('people_posting_prerequisites_admits(');
  });
});
