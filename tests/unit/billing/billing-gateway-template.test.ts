import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const read = (file: string) =>
  readFileSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)), 'utf8');

const cfg = loadNativeApiPaths(
  fileURLToPath(new URL('../../../scripts/local/native-api-paths.json', import.meta.url)),
);
const env = {
  NODE_ENV: 'test' as const,
  ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths,
};

const batch = [
  { method: 'GET', path: 'billing', file: 'modules/billing/server/src/adapters/billing_http.rs', handler: 'workspace_handler' },
  { method: 'POST', path: 'billing/costs/record', file: 'modules/billing/server/src/adapters/billing_http.rs', handler: 'record_handler' },
  { method: 'POST', path: 'billing/costs/delete', file: 'modules/billing/server/src/adapters/billing_http.rs', handler: 'delete_handler' },
  { method: 'POST', path: 'billing/costs/complete', file: 'modules/billing/server/src/adapters/billing_http.rs', handler: 'complete_handler' },
  { method: 'POST', path: 'billing/invoices', file: 'modules/billing/server/src/adapters/invoice_http.rs', handler: 'create_handler' },
  { method: 'POST', path: 'billing/invoices/{invoice_id}/update', file: 'modules/billing/server/src/adapters/invoice_http.rs', handler: 'update_handler' },
  { method: 'POST', path: 'billing/invoices/{invoice_id}/finalize', file: 'modules/billing/server/src/adapters/invoice_http.rs', handler: 'finalize_handler' },
  { method: 'POST', path: 'billing/invoices/{invoice_id}/void', file: 'modules/billing/server/src/adapters/invoice_http.rs', handler: 'void_handler' },
  { method: 'POST', path: 'billing/target/evidence/operating-cost', file: 'modules/billing/server/src/adapters/target_evidence_http.rs', handler: 'operating_handler' },
  { method: 'POST', path: 'billing/target/evidence/capacity', file: 'modules/billing/server/src/adapters/target_evidence_http.rs', handler: 'capacity_handler' },
  { method: 'POST', path: 'billing/target/extra', file: 'modules/billing/server/src/adapters/target_evidence_http.rs', handler: 'extra_handler' },
  { method: 'POST', path: 'billing/target/provider/cost', file: 'modules/billing/server/src/adapters/target_provider_http.rs', handler: 'cost_handler' },
  { method: 'POST', path: 'billing/target/provider/statement', file: 'modules/billing/server/src/adapters/target_provider_http.rs', handler: 'statement_handler' },
  { method: 'POST', path: 'billing/target/rate', file: 'modules/billing/server/src/adapters/target_rate_http.rs', handler: 'rate_handler' },
  { method: 'POST', path: 'billing/target/rollout/approve', file: 'modules/billing/server/src/adapters/target_rollout_http.rs', handler: 'approve_handler' },
  { method: 'POST', path: 'billing/evidence/access', file: 'modules/billing/server/src/adapters/access_event_http.rs', handler: 'append_handler' },
  { method: 'POST', path: 'billing/owner-write', file: 'modules/billing/server/src/adapters/access_event_http.rs', handler: 'owner_write_handler' },
  { method: 'POST', path: 'billing/jobs/retry', file: 'modules/billing/server/src/adapters/retry_job_http.rs', handler: 'retry_handler' },
  { method: 'POST', path: 'billing/hosted/enroll', file: 'modules/billing/server/src/adapters/enroll_http.rs', handler: 'enroll_handler' },
  { method: 'POST', path: 'billing/target/approve', file: 'modules/billing/server/src/adapters/target_approve_http.rs', handler: 'approve_handler' },
];

const mounts = [
  'erpx_billing_server::public::billing_http::billing_router(billing_targets)',
  'erpx_billing_server::public::invoice_http::billing_invoice_router(',
  'erpx_billing_server::public::target_evidence_http::billing_target_evidence_router(',
  'erpx_billing_server::public::target_provider_http::billing_target_provider_router(',
  'erpx_billing_server::public::target_rate_http::billing_rate_target_router(',
  'erpx_billing_server::public::target_rollout_http::billing_target_rollout_router(',
  'erpx_billing_server::public::access_event_http::billing_access_event_router(',
  'erpx_billing_server::public::retry_job_http::billing_retry_job_router(',
  'erpx_billing_server::public::enroll_http::billing_enroll_router(',
  'erpx_billing_server::public::target_approve_http::billing_approve_target_router(',
];

describe('Billing gateway template batch (OC335)', () => {
  it('pins exactly one template entry per batch path', () => {
    for (const { method, path } of batch) {
      const hits = (cfg.holdingPaths ?? []).filter((e) => e.path === path);
      expect(hits, path).toEqual([{ method, path }]);
    }
  });

  it('pins the mounted Rust routes in the owner routers and composition', () => {
    for (const { method, path, file, handler } of batch) {
      expect(read(file), path).toContain(
        `"/api/v1/holdings/{holding_slug}/${path}",\n            ${method.toLowerCase()}(${handler})`,
      );
    }
    const composed = read('platform/composition/src/private_development_api.rs');
    for (const mount of mounts) expect(composed, mount).toContain(mount);
  });

  it('routes the batch method on every registered Holding and nothing else', () => {
    for (const { method, path } of batch) {
      const concrete = path.replaceAll('{invoice_id}', 'inv-1');
      // GET billing/evidence/access matches the existing GET billing/evidence/{id} template.
      const other = path === 'billing/evidence/access' ? 'DELETE' : method === 'GET' ? 'POST' : 'GET';
      for (const { hostname, holdingSlug } of holdingHosts) {
        const url = `/api/v1/holdings/${holdingSlug}/${concrete}`;
        expect(nativeApiPath(env, url, hostname, method), `${method} ${url} on ${hostname}`).toBe(true);
        expect(nativeApiPath(env, url, hostname, other), `${other} ${url} on ${hostname}`).toBe(false);
      }
    }
    expect(
      nativeApiPath(env, '/api/v1/holdings/acme/billing', 'unregistered.example.test', 'GET'),
    ).toBe(false);
  });
});
