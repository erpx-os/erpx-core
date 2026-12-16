import { describe, expect, it } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { holdingHosts } from '../../../platform/contracts/src/holding-hosts';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Route-gone / pin / mount contract for the finance catch-all
// (`/api/v1/holdings/{holdingSlug}/finance/{...path}`, impl.r16w09).
// The deletion, pin and mount blocks turn green only when the lead
// integration steps in `.scratch/dev/lanes/r16w09/REPORT.md` land; the
// owner-parity block is green owner-side today and guards the
// classifier in `modules/finance/server/src/domain/finance_catchall.rs`
// against drift from the retained TS handler.

const HANDLER = 'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts';
const CONSUMERS = [
  'apps/sales/src/app/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts',
  'apps/finance/src/app/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts',
];
const EXPORT_KEY = './routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route';

// Exact pins the lead adds for the served native surface. Journal
// edit/create/reversal-workspace and bare GET invoices/{id} +
// payments/{id} have no mounted router (classifier-only) and stay
// unpinned under the cutover waiver.
const NEW_PINS: Array<{ method: string; path: string }> = [
  // Rust workspace reads (existing owner routers, to be mounted).
  { method: 'GET', path: 'finance/due-drafts' },
  { method: 'GET', path: 'finance/instruments' },
  { method: 'GET', path: 'finance/asset-policies' },
  { method: 'GET', path: 'finance/book-adjustments' },
  { method: 'GET', path: 'finance/business-contracts' },
  { method: 'GET', path: 'finance/company-tools' },
  { method: 'GET', path: 'finance/book-mappings' },
  { method: 'GET', path: 'finance/accounting-profiles' },
  { method: 'GET', path: 'finance/financial-events' },
  { method: 'GET', path: 'finance/withholding-months' },
  { method: 'GET', path: 'finance/withholding-months/{id}/export' },
  { method: 'GET', path: 'finance/charts' },
  { method: 'GET', path: 'finance/periods' },
  { method: 'GET', path: 'finance/aging' },
  { method: 'GET', path: 'finance/engines' },
  { method: 'GET', path: 'finance/intercompany' },
  { method: 'GET', path: 'finance/group-entities' },
  // Native transports (composition-mounted readbacks/commands).
  { method: 'GET', path: 'finance/journals/{id}/workspace' },
  { method: 'GET', path: 'finance/invoices/{id}/workspace' },
  { method: 'GET', path: 'finance/payments/{id}/workspace' },
  { method: 'GET', path: 'finance/bank' },
  { method: 'GET', path: 'finance/periods/{id}/workspace' },
  { method: 'GET', path: 'finance/supplier-batches/{id}/export' },
  { method: 'POST', path: 'finance/supplier-batches' },
  { method: 'POST', path: 'finance/supplier-batches/{id}/approve' },
  { method: 'POST', path: 'finance/supplier-batches/{id}/cancel' },
  { method: 'POST', path: 'finance/supplier-batches/{id}/export' },
  { method: 'POST', path: 'finance/supplier-instructions/{id}/result' },
  { method: 'POST', path: 'finance/supplier-instructions/{id}/confirm' },
  // Rust command router already landed owner-side (unmounted).
  { method: 'POST', path: 'finance/revenue-obligations/{id}/recognize' },
];

describe('finance catch-all route-gone (native-owned)', () => {
  const repoFile = (p: string) => fileURLToPath(new URL(`../../../${p}`, import.meta.url));
  const read = (p: string) => readFileSync(repoFile(p), 'utf8');
  const checkedIn = loadNativeApiPaths(repoFile('scripts/local/native-api-paths.json'));
  const environment = { ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(checkedIn, holdingHosts).paths };

  it('deletes the TS catch-all handler, both app consumers, and the workplace export', () => {
    for (const file of [HANDLER, ...CONSUMERS]) expect(existsSync(repoFile(file)), file).toBe(false);
    const pkg = JSON.parse(read('platform/workplace/package.json')) as { exports?: Record<string, string> };
    expect(pkg.exports?.[EXPORT_KEY]).toBeUndefined();
  });

  it('pins every Rust-workspace, transport and landed command subpath on every holding host', () => {
    for (const pin of NEW_PINS) expect(checkedIn.holdingPaths, JSON.stringify(pin)).toContainEqual(pin);
    for (const { hostname, holdingSlug } of holdingHosts) {
      const base = `/api/v1/holdings/${holdingSlug}/finance`;
      expect(nativeApiPath(environment, `${base}/instruments`, hostname, 'GET'), `${hostname} GET instruments`).toBe(true);
      expect(nativeApiPath(environment, `${base}/periods`, hostname, 'GET'), `${hostname} GET periods`).toBe(true);
      expect(nativeApiPath(environment, `${base}/journals/j1/workspace`, hostname, 'GET'), `${hostname} GET journal workspace`).toBe(true);
      expect(nativeApiPath(environment, `${base}/revenue-obligations/o1/recognize`, hostname, 'POST'), `${hostname} POST recognize`).toBe(true);
      expect(nativeApiPath(environment, `${base}/supplier-batches/b1/approve`, hostname, 'POST'), `${hostname} POST supplier approve`).toBe(true);
      expect(nativeApiPath(environment, `${base}/instruments`, hostname, 'POST'), `${hostname} POST instruments`).toBe(true);
      // Unported/classifier-only families stay unpinned (no silent native claim).
      expect(nativeApiPath(environment, `${base}/journals/j1/edit-workspace`, hostname, 'GET'), `${hostname} GET journal edit-workspace`).toBe(false);
      expect(nativeApiPath(environment, `${base}/ai`, hostname, 'GET'), `${hostname} GET ai`).toBe(false);
      expect(nativeApiPath(environment, `${base}/instruments`, 'unregistered.example.test', 'GET')).toBe(false);
    }
    const [first, second] = holdingHosts;
    if (!first || !second) throw new Error('two holding hosts required');
    expect(nativeApiPath(environment, `/api/v1/holdings/${first.holdingSlug}/finance/instruments`, second.hostname, 'GET')).toBe(false);
  });

  it('keeps the native finance_surface admission + family merges in composition', () => {
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain('let finance_surface = path_segments');
    expect(composition).toContain('.finance_targets');
    expect(composition).toContain('if !finance_book_rule_targets.is_empty() {');
    expect(composition).toContain('finance_book_rule_command_http_router_with_origin_policy');
    expect(composition).toContain('if !finance_accounting_profiles_command_targets.is_empty() {');
  });

  it('pins owner classifier parity against the retained TS contract', () => {
    const domain = read('modules/finance/server/src/domain/finance_catchall.rs');
    const application = read('modules/finance/server/src/application/finance_catchall.rs');
    for (const key of ['classify_get', 'classify_post', 'ORIGIN_FORBIDDEN', 'IDEMPOTENCY_KEY_REQUIRED', 'Finance AI action not found.', 'Expense setup resource not found.', 'Finance resource not found.'])
      expect(domain, key).toContain(key);
    for (const key of ['resolve_get', 'resolve_post', 'unserved_error', 'transport_miss_error', 'EXPENSE_API_MOVED'])
      expect(application, key).toContain(key);
    // The TS handler the classifier mirrored is deleted by this cutover;
    // the owner key assertions above remain the classifier drift guard.
    expect(application).toContain('requires_actor');
  });
});
