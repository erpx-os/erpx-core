import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// r16w11 parity contract for the retained Next people catch-all:
//   platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts
// This file asserts (a) the owner-local Rust slices that already cover
// catch-all GET branches, (b) the gateway pins that already own
// payroll-runs/organization subpaths natively, and (c) the route-gone
// end state. Assertions in (c) FAIL until the lead lands the verbatim
// steps in .scratch/dev/lanes/r16w11/REPORT.md (mounts, pins, TS
// deletions); they are the deletion-ready gate, not a current-state
// snapshot. Sibling register entries (people/roster, people/access,
// people/hr-settings, people/explorer-detail, people/evaluation,
// people/relationships, hire-handoffs/{id}/pay-groups,
// learning-/project-worker-startup) are separate Next handlers and are
// not asserted here except where their app re-exports already retired.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handler =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts';

describe('people catch-all owner slices (parity, present today)', () => {
  it('serves the r16w11 hire-handoffs queue + templates reads owner-locally', () => {
    const http = read(
      'modules/people-payroll/server/src/adapters/native_r3_people_catchall_reads/http.rs',
    );
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/people/hire-handoffs"',
    );
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/people/templates"');
    const postgres = read(
      'modules/people-payroll/server/src/adapters/native_r3_people_catchall_reads/postgres.rs',
    );
    expect(postgres).toContain('talent_hire_handoffs');
    expect(postgres).toContain('people_holding_templates');
    const pubMod = read('modules/people-payroll/server/src/public/mod.rs');
    expect(pubMod).toContain('pub mod native_r3_people_catchall_reads;');
  });

  it('has owner slices for the earlier GET reads (tail, money, deferred, country)', () => {
    for (const slice of [
      'native_r3_payroll_tail_reads',
      'native_r3_payroll_money_reads',
      'native_r3_payroll_deferred',
      'native_r3_people_country_packs',
    ]) {
      const http = read(
        `modules/people-payroll/server/src/adapters/${slice}/http.rs`,
      );
      expect(http, slice).toContain('pub fn router(');
    }
    const tail = read(
      'modules/people-payroll/server/src/adapters/native_r3_payroll_tail_reads/http.rs',
    );
    for (const path of [
      'people/payroll/thai-configuration',
      'people/payroll/posting-options',
      'people/payroll/cost-assignments/{id}',
      'people/pay-groups/{id}/schedule',
      'people/payroll/runs/{id}/liabilities',
      'people/payroll/runs/{id}/review-file',
      'people/payments/batches/{id}/file',
      'people/summary',
    ]) {
      expect(tail, path).toContain(path);
    }
  });

  it('keeps the already-native payroll-runs subpaths gateway-pinned', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) =>
      entry.path.startsWith('people/payroll/runs'),
    );
    expect(pins).toEqual(
      expect.arrayContaining([
        { method: 'GET', path: 'people/payroll/runs' },
        { method: 'POST', path: 'people/payroll/runs' },
        { method: 'GET', path: 'people/payroll/runs/{id}' },
        { method: 'POST', path: 'people/payroll/runs/{id}/approve' },
      ]),
    );
  });
});

describe('people catch-all route-gone end state (lead deletion gate)', () => {
  it('has no Next catch-all handler and no app re-exports', () => {
    expect(existsSync(resolve(root, handler))).toBe(false);
    expect(
      existsSync(
        resolve(
          root,
          'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        resolve(
          root,
          'apps/learn/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
        ),
      ),
    ).toBe(false);
    expect(
      existsSync(
        resolve(
          root,
          'apps/projects/src/app/api/v1/holdings/[holdingSlug]/people/[...path]/route.ts',
        ),
      ),
    ).toBe(false);
  });

  it('routes every former catch-all subpath to native by exact gateway pins', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const paths = new Set(config.holdingPaths.map((entry) => `${entry.method} ${entry.path}`));
    for (const pin of [
      'GET people/hire-handoffs',
      'GET people/templates',
      'GET people/payroll/payslips',
      'GET people/payroll/advances',
      'GET people/payroll/recoveries',
      'GET people/country-packs',
      'GET people/payroll/thai-configuration',
      'GET people/summary',
    ]) {
      expect(paths.has(pin), pin).toBe(true);
    }
  });
});
