import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the entry-[6] deletion stamp: the TS handler and slices
// are gone; native Rust slice B owns GET people/hr-settings at its
// exact path behind the composition HR-settings bind.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const gone = [
  'products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/people/hr-settings/route.ts',
  'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/hr-settings/route.ts',
  'modules/people-payroll/server/src/domain/people-hr-settings.ts',
  'modules/people-payroll/server/src/application/people-hr-settings.ts',
  'modules/people-payroll/server/src/adapters/people-hr-settings.ts',
  'modules/people-payroll/server/src/public/people-hr-settings.ts',
  'modules/people-payroll/server/src/adapters/native_r3_hr_settings/http.rs',
  'modules/people-payroll/server/src/domain/native_r3_people_hr_settings.rs',
];

describe('people hr-settings route gone (native-owned)', () => {
  it('deletes the TS handler, slices, and losing Rust trees', () => {
    for (const file of gone) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps the canonical B slice, gated bind, mount, and pin', () => {
    const slice = 'modules/people-payroll/server/src/adapters/native_r3_people_core';
    expect(read(`${slice}/domain.rs`)).toContain('INVALID_HR_SETTING');
    expect(read(`${slice}/http.rs`)).toContain('canonical_destination_links');
    expect(read('platform/composition/src/people_hr_settings_bind.rs')).toContain(
      'bind_people_core_ports',
    );
    expect(read('platform/composition/src/people_hr_settings_bind.rs')).toContain(
      'GatedLeaveAdministration',
    );
    const mounts = read('platform/composition/src/native_lane_mounts.rs');
    expect(mounts).toContain('people_hr_settings_bind::bind_people_core_ports');
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(
      gateway.holdingPaths.filter((e) => e.path === 'people/hr-settings'),
    ).toEqual([{ method: 'GET', path: 'people/hr-settings' }]);
  });
});
