import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Landed with the r15w17 hire-pay-groups cutover: GET|POST
// .../people/hire-handoffs/{id}/pay-groups is native-owned in Rust
// (people-payroll consolidated router; people-core duplicate GET
// removed). Waiver (register): presenter screens still call the TS
// hireHandoffWorkspace non-strict stack until presenter migration.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('hire pay-groups route is retired native', () => {
  it('has no Next handler and no app re-exports', () => {
    expect(existsSync(resolve(root, 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/people/hire-handoffs/[id]/pay-groups/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/recruit/src/app/api/v1/holdings/[holdingSlug]/people/hire-handoffs/[id]/pay-groups/route.ts'))).toBe(false);
    expect(existsSync(resolve(root, 'apps/people/src/app/api/v1/holdings/[holdingSlug]/people/hire-handoffs/[id]/pay-groups/route.ts'))).toBe(false);
    expect(read('platform/workplace/package.json')).not.toContain('pay-groups/route');
  });

  it('serves pay-groups from the consolidated owner router behind the native boundary', () => {
    const mount = read('platform/composition/src/native_lane_mounts.rs');
    expect(mount).toContain('native_r3_hire_pay_groups::router(');
    expect(mount).toContain('HirePayGroupsPorts::with_production_pg(');
    const core = read('modules/people-payroll/server/src/adapters/native_r3_people_core/http.rs');
    expect(core).not.toContain('.route(PAY_GROUPS_PATH, get(pay_groups))');
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('let hire_pay_groups_post');
    expect(pda).toContain('|| hire_pay_groups_post');
  });

  it('routes pay-groups to native by the exact gateway entries', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path === 'hire-handoffs/{id}/pay-groups');
    expect(pins).toEqual([
      { method: 'GET', path: 'hire-handoffs/{id}/pay-groups' },
      { method: 'POST', path: 'hire-handoffs/{id}/pay-groups' },
    ]);
  });
});
