import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Owner-parity pins for GET|POST /api/v1/front-access/quick-access (r16w19):
// the identity ingress router (account_entry_http) plus the native backend
// over composition ports (native_r3_front_quick_access) own the whole
// retired TS request order — session, catalogue ids only for non-empty
// pins, preference read/save, and the duplicate-allowing reply pin.
// Composition mount + gateway pin + TS handler deletion are lead steps;
// the route-gone assertions land with that cutover.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('front quick-access native owner', () => {
  it('keeps the exact ingress route, guards and backend trait in the entry router', () => {
    const http = read('modules/identity-access/server/src/adapters/account_entry_http.rs');
    expect(http).toContain('pub fn front_quick_access_router(');
    expect(http).toContain('"/api/v1/front-access/quick-access"');
    expect(http).toContain('pub trait FrontQuickAccessBackend');
    expect(http).toContain('ORIGIN_FORBIDDEN');
    expect(http).toContain('IDEMPOTENCY_KEY_REQUIRED');
    expect(http).toContain('FrontQuickAccessApp');
  });

  it('executes the retired request order in the native backend', () => {
    const backend = read('modules/identity-access/server/src/adapters/native_r3_front_quick_access.rs');
    expect(backend).toContain('impl FrontQuickAccessBackend for NativeR3FrontQuickAccessBackend');
    expect(backend).toContain('pub trait FrontQuickAccessPorts');
    expect(backend).toContain('session_user_id');
    expect(backend).toContain('company_choice_ids');
    expect(backend).toContain('read_preference');
    expect(backend).toContain('save_preference');
    expect(backend).toContain('pub fn native_r3_front_quick_access_router(');
    const domain = read('modules/identity-access/server/src/domain/native_r3_front_quick_access.rs');
    expect(domain).toContain('"front-picker"');
    expect(domain).toContain('pub fn pin_front_preference');
    expect(domain).toContain('available_ids_for_change');
  });

  it('publishes the backend through the public owner port', () => {
    const pubMod = read('modules/identity-access/server/src/public/mod.rs');
    expect(pubMod).toContain('pub mod native_r3_front_quick_access;');
    const port = read('modules/identity-access/server/src/public/native_r3_front_quick_access.rs');
    expect(port).toContain('NativeR3FrontQuickAccessBackend');
    expect(port).toContain('native_r3_front_quick_access_router');
    expect(port).toContain('FrontQuickAccessPorts');
  });

  it('keeps the TS bridge forwarding GET and POST to the exact native path', () => {
    const bridge = read('modules/identity-access/server/src/adapters/native-account-entry.ts');
    expect(bridge).toContain('export async function nativeFrontQuickAccess');
    expect(bridge).toContain("'/api/v1/front-access/quick-access', 'GET'");
    expect(bridge).toContain("'/api/v1/front-access/quick-access', 'POST'");
    expect(bridge).toContain('preference(data, false)');
  });
});
