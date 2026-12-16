import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const read = (file: string) =>
  readFileSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)), 'utf8');
const exists = (file: string) =>
  existsSync(fileURLToPath(new URL(`../../../${file}`, import.meta.url)));

const cfg = loadNativeApiPaths(
  fileURLToPath(new URL('../../../scripts/local/native-api-paths.json', import.meta.url)),
);
const env = {
  NODE_ENV: 'test' as const,
  ERPX_DEV_NATIVE_PATHS: expandNativeApiPaths(cfg, holdingHosts).paths,
};

describe('PMS staff booking-changes Next route retirement', () => {
  it('keeps the shared POST handler and the apps/pms re-export unresolvable', () => {
    for (const file of [
      'modules/pms/ui/src/routes/api/v1/holdings/[holdingSlug]/pms/booking-changes/route.ts',
      'apps/pms/src/app/api/v1/holdings/[holdingSlug]/pms/booking-changes/route.ts',
      'apps/compat/src/app/api/v1/holdings/[holdingSlug]/pms/booking-changes/route.ts',
    ]) expect(exists(file), file).toBe(false);
    expect(exists('modules/pms/server/src/adapters/pms_http.rs')).toBe(true);
  });

  it('pins the mounted Rust route, strict parser, composition backend and data envelope', () => {
    const http = read('modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain(
      '"/api/v1/holdings/{holding_slug}/pms/booking-changes",\n            post(staff_booking_change_command)',
    );
    expect(http).toContain('pub fn parse_staff_booking_change_command');
    expect(http).toContain('async fn staff_booking_change_command');
    expect(http).toContain('serde_json::json!({"data": self.data, "context": self.context})');
    const backend = read('platform/composition/src/pms.rs');
    expect(backend).toContain('fn staff_booking_change');
    expect(backend).toContain('StaffBookingChangeOutcome::Quote(quoted)');
    expect(backend).toContain('booking_response_data(&confirmed)');
    expect(read('platform/composition/src/private_development_api.rs')).toContain(
      'erpx_pms_server::public::pms_http::pms_http_router(pms_targets)',
    );
  });

  it('keeps the browser command on the same POST URL with its idempotency key', () => {
    const browser = read('modules/pms/ui/src/components/staff-booking-change.tsx');
    expect(browser).toContain('/pms/booking-changes');
    expect(browser).toContain("method:'POST'");
    expect(browser).toContain("'Idempotency-Key':key.current");
  });

  it('routes only POST to booking-changes on every registered Holding', () => {
    expect(cfg.holdingPaths?.filter((e) => e.path === 'pms/booking-changes')).toEqual([
      { method: 'POST', path: 'pms/booking-changes' },
    ]);
    for (const { hostname, holdingSlug } of holdingHosts) {
      const url = `/api/v1/holdings/${holdingSlug}/pms/booking-changes`;
      expect(nativeApiPath(env, url, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(env, url, hostname, 'GET'), hostname).toBe(false);
    }
    expect(
      nativeApiPath(env, '/api/v1/holdings/acme/pms/booking-changes', 'unregistered.example.test', 'POST'),
    ).toBe(false);
  });
});
