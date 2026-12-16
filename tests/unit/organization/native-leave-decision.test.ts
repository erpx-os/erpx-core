import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import {
  nativeLeaveOverrideDecision,
  type NativeLeaveDecisionSender,
} from '../../../modules/organization/server/src/adapters/native-leave-decision';
import type { WorkContext } from '@erpx/identity-access-server/public/authorization';

const ENV = 'ERPX_NATIVE_PEOPLE_PAYROLL_CONFIG';
const CONFIG = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:3197',
  timeoutMs: 10000,
  holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'h001' }],
});

const actor = {
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'acme-co',
  userId: 'u-owner',
  assignmentId: 'as-owner',
  authority: { sessionId: 's-1', revision: 3, assignmentVersion: 2 },
  scope: { kind: 'holding', holdingId: 'h001', holdingSlug: 'acme', holdingName: 'Acme', companyId: 'acme-co' },
} as unknown as WorkContext;

type Call = { url: URL; init: { method: string; headers: Record<string, string>; body?: string }; timeoutMs: number };

function stubSender(response: () => Response) {
  const calls: Call[] = [];
  const sender: NativeLeaveDecisionSender = async (url, init, timeoutMs) => {
    calls.push({ url, init, timeoutMs });
    return response();
  };
  return { calls, sender };
}

const ok = (state = 'approved') => () => new Response(
  JSON.stringify({ data: { id: 'leave-1', state, version: 2 } }),
  { status: 200, headers: { 'content-type': 'application/json' } },
);

const input = { id: 'leave-1', expectedVersion: 1, reason: 'Manager unavailable; reviewed the request' } as const;

describe('nativeLeaveOverrideDecision', () => {
  afterEach(() => vi.unstubAllEnvs());

  it('posts an approve override with the session proof and the rendered selection', async () => {
    vi.stubEnv(ENV, CONFIG);
    const { calls, sender } = stubSender(ok());
    const result = await nativeLeaveOverrideDecision(actor, 'session=abc', { ...input, outcome: 'approve' }, 'key-1', sender);
    expect(result).toEqual({ id: 'leave-1', state: 'approved', version: 2 });
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url.pathname).toBe('/api/v1/holdings/acme/leave-requests/leave-1/approve');
    expect(calls[0]!.init.method).toBe('POST');
    expect(JSON.parse(calls[0]!.init.body!)).toEqual({ expectedVersion: 1, note: input.reason, override: true });
    expect(calls[0]!.init.headers).toMatchObject({
      host: 'acme.jesadakorn.com',
      origin: 'https://acme.jesadakorn.com',
      cookie: 'session=abc',
      'idempotency-key': 'key-1',
      'x-erpx-context-company': 'acme-co',
      'x-erpx-context-user': 'u-owner',
      'x-erpx-context-assignment': 'as-owner',
      'x-erpx-context-revision': '3',
      'x-erpx-context-assignment-version': '2',
    });
  });

  it('posts a reject override to transition with action reject', async () => {
    vi.stubEnv(ENV, CONFIG);
    const { calls, sender } = stubSender(ok('rejected'));
    const result = await nativeLeaveOverrideDecision(actor, 'session=abc', { ...input, outcome: 'reject' }, 'key-2', sender);
    expect(result).toEqual({ id: 'leave-1', state: 'rejected', version: 2 });
    expect(calls[0]!.url.pathname).toBe('/api/v1/holdings/acme/leave-requests/leave-1/transition');
    expect(JSON.parse(calls[0]!.init.body!)).toEqual({ action: 'reject', expectedVersion: 1, note: input.reason, override: true });
  });

  it('forwards branch and department workspace slugs from the scope', async () => {
    vi.stubEnv(ENV, CONFIG);
    const scoped = {
      ...actor,
      scope: { kind: 'department', holdingId: 'h001', holdingSlug: 'acme', holdingName: 'Acme', companyId: 'acme-co', branchId: 'b-1', branchSlug: 'hq', branchName: 'HQ', departmentId: 'd-1', departmentSlug: 'people', departmentName: 'People' },
    } as unknown as WorkContext;
    const { calls, sender } = stubSender(ok());
    await nativeLeaveOverrideDecision(scoped, 'session=abc', { ...input, outcome: 'approve' }, 'key-3', sender);
    expect(calls[0]!.init.headers).toMatchObject({
      'x-erpx-workspace-branch': 'hq',
      'x-erpx-workspace-department': 'people',
    });
  });

  it('fails closed without the session cookie and never calls the PDA', async () => {
    vi.stubEnv(ENV, CONFIG);
    const { calls, sender } = stubSender(ok());
    await expect(nativeLeaveOverrideDecision(actor, null, { ...input, outcome: 'approve' }, 'key-4', sender))
      .rejects.toMatchObject({ status: 503, code: 'PEOPLE_PAYROLL_LEAVE_DECISION_COOKIE_REQUIRED' });
    expect(calls).toHaveLength(0);
  });

  it('fails closed without the rendered work selection and never calls the PDA', async () => {
    vi.stubEnv(ENV, CONFIG);
    const unselected = { ...actor, authority: undefined } as unknown as WorkContext;
    const { calls, sender } = stubSender(ok());
    await expect(nativeLeaveOverrideDecision(unselected, 'session=abc', { ...input, outcome: 'approve' }, 'key-5', sender))
      .rejects.toMatchObject({ status: 503, code: 'PEOPLE_PAYROLL_LEAVE_DECISION_SELECTION_REQUIRED' });
    expect(calls).toHaveLength(0);
  });

  it('fails closed when the config is absent or the Holding is unregistered', async () => {
    vi.stubEnv(ENV, '');
    const absent = stubSender(ok());
    await expect(nativeLeaveOverrideDecision(actor, 'session=abc', { ...input, outcome: 'approve' }, 'key-6', absent.sender))
      .rejects.toMatchObject({ status: 503, code: 'PEOPLE_PAYROLL_LEAVE_DECISION_UNAVAILABLE' });
    expect(absent.calls).toHaveLength(0);
    vi.stubEnv(ENV, CONFIG);
    const foreign = { ...actor, holdingId: 'h002', holdingSlug: 'northstar' } as unknown as WorkContext;
    const unknown = stubSender(ok());
    await expect(nativeLeaveOverrideDecision(foreign, 'session=abc', { ...input, outcome: 'approve' }, 'key-7', unknown.sender))
      .rejects.toMatchObject({ status: 503, code: 'PEOPLE_PAYROLL_LEAVE_DECISION_UNAVAILABLE' });
    expect(unknown.calls).toHaveLength(0);
  });

  it('passes a PDA 4xx rejection through with its status and code', async () => {
    vi.stubEnv(ENV, CONFIG);
    const { sender } = stubSender(() => new Response(
      JSON.stringify({ error: { code: 'WORK_CONTEXT_CHANGED', message: 'Your selected work context changed.' } }),
      { status: 409, headers: { 'content-type': 'application/json' } },
    ));
    await expect(nativeLeaveOverrideDecision(actor, 'session=abc', { ...input, outcome: 'approve' }, 'key-8', sender))
      .rejects.toMatchObject({ status: 409, code: 'WORK_CONTEXT_CHANGED' });
  });

  it('maps a PDA 5xx to the unavailable error instead of leaking it', async () => {
    vi.stubEnv(ENV, CONFIG);
    const { sender } = stubSender(() => new Response(
      JSON.stringify({ error: { code: 'PEOPLE_PAYROLL_LEAVE_BACKEND_UNAVAILABLE', message: 'hidden detail' } }),
      { status: 503, headers: { 'content-type': 'application/json' } },
    ));
    await expect(nativeLeaveOverrideDecision(actor, 'session=abc', { ...input, outcome: 'reject' }, 'key-9', sender))
      .rejects.toMatchObject({ status: 503, code: 'PEOPLE_PAYROLL_LEAVE_DECISION_UNAVAILABLE' });
  });

  it('fails closed on a malformed success payload', async () => {
    vi.stubEnv(ENV, CONFIG);
    const { sender } = stubSender(() => new Response(
      JSON.stringify({ data: { id: 'leave-1' } }),
      { status: 200, headers: { 'content-type': 'application/json' } },
    ));
    await expect(nativeLeaveOverrideDecision(actor, 'session=abc', { ...input, outcome: 'approve' }, 'key-10', sender))
      .rejects.toMatchObject({ status: 503, code: 'PEOPLE_PAYROLL_LEAVE_DECISION_UNAVAILABLE' });
  });

  it('rejects an invalid leave id before any call', async () => {
    vi.stubEnv(ENV, CONFIG);
    const { calls, sender } = stubSender(ok());
    await expect(nativeLeaveOverrideDecision(actor, 'session=abc', { id: 'a/b', outcome: 'approve', expectedVersion: 1, reason: input.reason }, 'key-11', sender))
      .rejects.toMatchObject({ status: 422, code: 'VALIDATION_FAILED' });
    expect(calls).toHaveLength(0);
  });
});
