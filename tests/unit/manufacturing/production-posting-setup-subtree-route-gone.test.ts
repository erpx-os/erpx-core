// Register [42]: TS catch-all deleted; subtree served by the native
// posting_setup_subtree_router behind exact gateway pins (712).
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = 'api/v1/holdings/[holdingSlug]/production/posting-setup/[...path]/route.ts';

describe('production posting-setup subtree route is retired native', () => {
  it('has no Next handler and no app re-export', () => {
    expect(existsSync(resolve(root, `modules/manufacturing/ui/src/routes/${route}`))).toBe(false);
    expect(existsSync(resolve(root, `apps/manufacturing/src/app/${route}`))).toBe(false);
  });

  it('serves the subtree from the owner router behind the PDA boundary', () => {
    const http = read('modules/manufacturing/server/src/adapters/production_subtrees_http.rs');
    expect(http).toContain('pub fn posting_setup_subtree_router(');
    const backend = read('platform/composition/src/manufacturing_production_subtrees.rs');
    expect(backend).toContain('impl PostingSubtreeBackend');
    expect(backend).toContain('fn accounting_available');
    // Existing read/confirm port wired (r55w11 G1 closure, now over
    // the landed ExistingConfirmRepository application port).
    expect(backend).toContain('existing_view_unit');
    expect(backend).toContain('existing_confirm_unit');
    expect(backend).toContain('impl ExistingConfirmRepository for ExistingConfirmRepo');
    expect(backend).toContain('confirm_existing(&raw');
    expect(backend).toContain('execute_owner_write');
    // Family cores wired (r56w07): profiles view + create guards.
    expect(backend).toContain('posting_profiles_view(');
    expect(backend).toContain('guard_before_create(');
    expect(backend).toContain('created_reference_matches(');
    expect(backend).toContain('validate_family_request(');
    // Rate writer exported + locked (r55w11 G2/R1).
    expect(backend).toContain('confirm_rate_writer(');
    expect(backend).toContain('LOCK TABLE company_fx_rates IN ROW EXCLUSIVE MODE');
    const financePublic = read('modules/finance/server/src/public/native_r3_posting_prereq.rs');
    expect(financePublic).toContain('confirm_rate_writer');
    const mount = read('platform/composition/src/private_development_api.rs');
    expect(mount).toContain('posting_setup_subtree_router(');
    expect(mount).toContain('posting_subtree_backend(');
  });

  it('routes every subpath to native by exact gateway entries', () => {
    const config = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((e) => e.path.startsWith('production/posting-setup/'));
    expect(pins).toEqual([
      { method: 'GET', path: 'production/posting-setup/prerequisites' },
      { method: 'GET', path: 'production/posting-setup/profiles' },
      { method: 'POST', path: 'production/posting-setup/profiles' },
      { method: 'GET', path: 'production/posting-setup/existing' },
      { method: 'POST', path: 'production/posting-setup/existing/confirm' },
      { method: 'POST', path: 'production/posting-setup/charts' },
      { method: 'POST', path: 'production/posting-setup/accounts' },
      { method: 'POST', path: 'production/posting-setup/periods' },
      { method: 'POST', path: 'production/posting-setup/rates' },
      { method: 'POST', path: 'production/posting-setup/profiles/{id}/decide' },
    ]);
  });
});
