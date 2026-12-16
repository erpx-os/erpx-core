import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const clientPath = '../../../modules/identity-access/server/src/adapters/native-lane-10/client';
vi.mock('server-only', () => ({}));
const srcRoot = resolve(__dirname, '../../../modules/identity-access/server/src');
const source = (rel: string) => readFileSync(resolve(srcRoot, rel), 'utf8');
const devConfig = {
  privateBaseUrl: 'http://127.0.0.1:3198',
  timeoutMs: 10000,
  holdings: [
    { origin: 'https://acme.jesadakorn.com', host: 'acme.jesadakorn.com', holdingId: 'h001', holdingSlug: 'acme' },
    { origin: 'https://northstar.jesadakorn.com', host: 'northstar.jesadakorn.com', holdingId: 'h002', holdingSlug: 'northstar' },
    { origin: 'https://erpx-internal.jesadakorn.com', host: 'erpx-internal.jesadakorn.com', holdingId: 'h003', holdingSlug: 'erpx', companyId: 'platform' },
  ],
};
describe('native lane 10 TypeScript boundary', () => {
  it('deletes every owner SELECT and keeps no database fallback in account-access.ts', () => {
    const adapter = source('adapters/account-access.ts');
    expect(adapter).not.toMatch(/SELECT\s/i);
    expect(adapter).not.toMatch(/CONTROL_DB\.prepare/);
    expect(adapter).toContain("from './native-lane-10/client'");
    expect(source('adapters/native-lane-10/client.ts')).not.toMatch(/\.prepare\(|SELECT\s/i);
    const recovery = source('adapters/account-recovery.ts');
    expect(recovery).not.toMatch(/SELECT\s/i);
    expect(recovery).toContain("from './native-lane-10/client'");
  });

});

describe('native Account invitation inspection', () => {
  const accountOrigin = 'https://account-dev-erpx.jesadakorn.com';
  const token = 'synthetic proof+/?&';
  const invitation = { name: 'Person', email: 'person@example.test', existingAccount: true };

  afterEach(() => vi.unstubAllEnvs());

  it('uses the exact configured Account host and only the public native projection', async () => {
    const seen: Array<{ url?: string; method?: string; host?: string; cookie?: string }> = [];
    let body: unknown = { data: { ...invitation, internal: 'stripped' } };
    let status = 200;
    const owner = createServer((req, res) => {
      seen.push({ url: req.url, method: req.method, host: req.headers.host, cookie: req.headers.cookie });
      res.writeHead(status, { 'content-type': 'application/json' });
      res.end(JSON.stringify(body));
    });
    await new Promise<void>((resolve, reject) => {
      owner.once('error', reject);
      owner.listen(0, '127.0.0.1', resolve);
    });
    try {
      const address = owner.address();
      if (!address || typeof address === 'string') throw new Error('Missing owner fixture listener');
      vi.stubEnv('ERPX_NATIVE_ACCOUNT_SESSION_CONFIG', JSON.stringify({
        privateBaseUrl: `http://127.0.0.1:${address.port}`,
        accountOrigin, holdingOrigins: ['https://acme.jesadakorn.com'], timeoutMs: 1000,
      }));
      const { nativeInspectAccountInvitation } = await import('../../../modules/identity-access/server/src/adapters/native-account-http');
      const host = new URL(accountOrigin).host;
      await expect(nativeInspectAccountInvitation(token, 'acme.jesadakorn.com')).rejects.toMatchObject({ status: 404 });
      expect(seen).toEqual([]);
      await expect(nativeInspectAccountInvitation(token, host)).resolves.toEqual(invitation);
      expect(seen).toEqual([{
        url: '/api/v1/account-invitations?token=synthetic+proof%2B%2F%3F%26', method: 'GET', host, cookie: undefined,
      }]);
      body = { data: { ...invitation, existingAccount: 'yes' } };
      await expect(nativeInspectAccountInvitation(token, host)).rejects.toMatchObject({ code: 'NATIVE_ACCOUNT_RESPONSE_INVALID' });
      status = 403;
      body = { error: { message: token } };
      await expect(nativeInspectAccountInvitation(token, host)).rejects.toMatchObject({
        status: 403, code: 'INVITATION_UNAVAILABLE', message: 'The invitation could not be inspected.',
      });
    } finally {
      await new Promise<void>(resolve => owner.close(() => resolve()));
    }
  });
});

describe('native lane 10 multi-holding client', () => {
  let client: typeof import('../../../modules/identity-access/server/src/adapters/native-lane-10/client');
  beforeEach(async () => {
    vi.resetModules();
    vi.clearAllMocks();
    vi.stubEnv('ERPX_NATIVE_LANE_10_CONFIG', JSON.stringify(devConfig));
    client = await import(clientPath);
  });
  afterEach(() => {
    client.setAccountAccessReadForTest(undefined);
    vi.unstubAllEnvs();
    vi.restoreAllMocks();
    vi.resetModules();
  });

  it('selects the exact registered holding by holdingId + holdingSlug', async () => {
    const seen: Array<{ kind: string; values: Record<string, unknown>; company: string; host: string; slug: string }> = [];
    client.setAccountAccessReadForTest(async (kind, values, company, target) => {
      seen.push({ kind, values, company, host: target.host, slug: target.holdingSlug });
      if (kind === 'email_exists') return true;
      return 'pending';
    });
    expect(await client.nativeEmailExists('person@example.test', { holdingId: 'h001', holdingSlug: 'acme', companyId: 'c1' })).toBe(true);
    expect(await client.nativeInvitationStatus({ holdingId: 'h002', holdingSlug: 'northstar', companyId: 'c2' }, 'p1', 'inv_1')).toBe('pending');
    expect(seen).toEqual([
      { kind: 'email_exists', values: { email: 'person@example.test' }, company: 'c1', host: 'acme.jesadakorn.com', slug: 'acme' },
      { kind: 'invitation_status', values: { holding_id: 'h002', person_id: 'p1', invitation_id: 'inv_1' }, company: 'c2', host: 'northstar.jesadakorn.com', slug: 'northstar' },
    ]);
    expect(createHash('sha256').update(JSON.stringify({ kind: 'invitation_status', value: 'pending' })).digest('hex')).toBe(
      '45f6739eba125a1ad4c1b6d010ae3ffafd10d8bd5976e45fb032cdc24e948aa7',
    );
  });

  it('fails closed on unknown or mismatched targets with no first-holding default', async () => {
    for (const scope of [
      { holdingId: 'h999', holdingSlug: 'acme', companyId: 'c1' },
      { holdingId: 'h001', holdingSlug: 'northstar', companyId: 'c1' },
      { holdingId: 'h002', holdingSlug: 'acme', companyId: 'c1' },
    ])
      await expect(client.nativeInvitationStatus(scope, 'p1', 'inv_1')).rejects.toMatchObject({
        status: 503,
        code: 'ACCOUNT_ACCESS_READ_TARGET_UNAVAILABLE',
      });
    vi.stubEnv('ERPX_NATIVE_LANE_10_CONFIG', JSON.stringify({ ...devConfig, holdings: [] }));
    await expect(client.nativeEmailExists('person@example.test')).rejects.toMatchObject({
      status: 503,
      code: 'ACCOUNT_ACCESS_READ_CONFIGURATION_INVALID',
    });
  });

  it('routes Control account-recovery reads to the marked Control holding', async () => {
    const seen: Array<{ kind: string; values: Record<string, unknown>; company: string; host: string }> = [];
    client.setAccountAccessReadForTest(async (kind, values, company, target) => {
      seen.push({ kind, values, company, host: target.host });
      return kind === 'recovery_account_email' ? 'user@example.test' : 'job_1';
    });
    expect(await client.nativeRecoveryAccountEmail('u1')).toBe('user@example.test');
    expect(await client.nativeRecoveryLatestJobId('u1')).toBe('job_1');
    expect(seen).toEqual([
      { kind: 'recovery_account_email', values: { user_id: 'u1' }, company: 'platform', host: 'erpx-internal.jesadakorn.com' },
      { kind: 'recovery_latest_job', values: { user_id: 'u1' }, company: 'platform', host: 'erpx-internal.jesadakorn.com' },
    ]);
    client.setAccountAccessReadForTest(async () => ({ kind: 'recovery_latest_job', value: 42 }));
    await expect(client.nativeRecoveryLatestJobId('u1')).rejects.toMatchObject({
      status: 503,
      code: 'ACCOUNT_ACCESS_READ_RESPONSE_INVALID',
    });
  });

  it('fails closed on malformed shapes and transport failures', async () => {
    client.setAccountAccessReadForTest(async () => ({ kind: 'email_exists', value: { unexpected: true } }));
    await expect(client.nativeEmailExists('person@example.test')).rejects.toMatchObject({ status: 503, code: 'ACCOUNT_ACCESS_READ_RESPONSE_INVALID' });
    client.setAccountAccessReadForTest(undefined);
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockRejectedValueOnce(new Error('network'));
    await expect(client.nativeEmailExists('person@example.test')).rejects.toMatchObject({
      status: 503,
      code: 'ACCOUNT_ACCESS_READ_UNAVAILABLE',
    });
    expect(fetchSpy).toHaveBeenCalledOnce();
  });

  it('fails closed without configuration and rejects caller-supplied SQL', async () => {
    vi.stubEnv('ERPX_NATIVE_LANE_10_CONFIG', undefined);
    await expect(client.nativeEmailExists('person@example.test')).rejects.toMatchObject({
      status: 503,
      code: 'ACCOUNT_ACCESS_READ_CONFIGURATION_REQUIRED',
    });
    client.setAccountAccessReadForTest(async (kind) => ({ kind, value: true }));
    await expect(client.nativeEmailExists('DROP TABLE account_invitations')).rejects.toMatchObject({
      status: 422,
      code: 'ACCOUNT_ACCESS_READ_REQUEST_INVALID',
    });
  });
});
