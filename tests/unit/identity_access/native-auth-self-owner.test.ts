import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Owner-parity pins for the /api/auth/{...all} catch-all subpaths (r16w19):
// every subpath with a live consumer is native-owned in Rust —
// list-sessions/update-user (account_self_http), revoke-*/verify-password
// (account_session_ops_http), sign-in/email + get-session + sign-out
// (account_http), the credential family (account_credentials_http) and
// directory/sign-in (directory_http). The two legacy TS paths are exactly
// the ones the retained catch-all still delegates to Better Auth; the
// composition mounts, gateway catch-all entry and TS deletion are lead
// steps. sign-in/social + callback/directory-* are not registered by any
// createAuth caller (no directoryId is ever passed), and forget-password
// belongs to the unenabled email-otp plugin — see the lane REPORT.

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

describe('auth catch-all native owners', () => {
  it('serves list-sessions and update-user natively', () => {
    const self = read('modules/identity-access/server/src/adapters/account_self_http.rs');
    expect(self).toContain('pub fn account_self_router(');
    expect(self).toContain('"/api/auth/list-sessions"');
    expect(self).toContain('"/api/auth/update-user"');
    const pubMod = read('modules/identity-access/server/src/public/mod.rs');
    expect(pubMod).toContain('account_self_router');
  });

  it('serves the sensitive session operations natively', () => {
    const ops = read('modules/identity-access/server/src/adapters/account_session_ops_http.rs');
    for (const path of ['revoke-session', 'revoke-sessions', 'revoke-other-sessions', 'verify-password'])
      expect(ops).toContain(`"/api/auth/${path}"`);
    expect(ops).toContain('pub fn account_session_ops_router(');
    const sessions = read('modules/identity-access/server/src/public/account_sessions.rs');
    expect(sessions).toContain('account_session_ops_router');
    expect(sessions).toContain('PostgresSessionOpsRepository');
  });

  it('serves the session and credential families natively', () => {
    const http = read('modules/identity-access/server/src/adapters/account_http.rs');
    for (const path of ['get-session', 'sign-in/email', 'sign-out'])
      expect(http).toContain(`"/api/auth/${path}"`);
    const credentials = read('modules/identity-access/server/src/adapters/account_credentials_http.rs');
    for (const path of [
      'sign-up/email',
      'request-password-reset',
      'send-verification-email',
      'reset-password',
      'reset-password/{token}',
      'change-password',
      'verify-email',
    ])
      expect(credentials).toContain(`"/api/auth/${path}"`);
    const directory = read('modules/identity-access/server/src/adapters/directory_http.rs');
    expect(directory).toContain('"/api/auth/directory/sign-in"');
  });

  it('pins the two native successors in PDA and the owner guards', () => {
    const guards = read('modules/identity-access/server/src/adapters/account_self_guards.rs');
    expect(guards).toContain('pub const LIST_SESSIONS_PATH: &str = "/api/auth/list-sessions";');
    expect(guards).toContain('pub const UPDATE_USER_PATH: &str = "/api/auth/update-user";');
    expect(guards).toContain('pub fn guard_legacy_auth_request(');
    expect(guards).toContain('pub fn front_host_auth_admitted(');
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('account_self_router(auth.clone())');
    expect(pda).toContain('"/api/auth/update-user"');
    expect(pda).toContain('|| account_self_update');
  });
});
