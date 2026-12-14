import { afterEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import {
  NativeFollowupError,
  createNativeFollowupClient,
  customerFollowupChangeInput,
  customerFollowupCreateInput,
  nativeCustomerFollowupWorkspaceRead,
  nativeFollowupFailure,
  type NativeFollowupPageContext,
} from '../../../modules/sales/ui/src/public/native-sales-followups';

const incoming = (overrides: Record<string, string> = {}) =>
  new Headers({ host: 'acme.example.com', cookie: '__Host-erpx-product=session', ...overrides });
const actor: NativeFollowupPageContext = {
  userId: 'manager',
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  assignmentId: 'assignment-manager',
  role: 'sales_manager',
  assignmentScope: 'holding',
  authority: { revision: 7, assignmentVersion: 3 },
  modules: ['sales'],
  iam: { permissions: ['commerce.read', 'commerce.sales', 'commerce.approve'] },
};
const context = {
  userId: 'manager',
  holdingId: 'h001',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  branchSlug: null,
  departmentSlug: null,
  assignmentId: 'assignment-manager',
  assignmentVersion: 3,
  revision: 7,
  role: 'sales_manager',
  assignmentScopeKind: 'holding',
  modules: ['sales'],
  permissions: ['commerce.read', 'commerce.sales', 'commerce.approve'],
  expiresAt: 9_007_199_254_740_991,
};
const create = {
  orderId: 'order-1',
  expectedVersion: 1,
  ownerId: 'owner',
  dueDate: '2026-09-22',
  nextAction: 'Call the customer about installation requirements',
};
const change = {
  action: 'reassign' as const,
  expectedVersion: 1,
  ownerId: 'manager',
  dueDate: '2026-09-23',
  reason: 'Retain the original customer promise under a new owner',
};
const ok = (data: unknown) =>
  new Response(JSON.stringify({ data, context }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
const view = {
  order: { id: 'order-1', kind: 'sales' },
  items: [{ id: 'followup-1' }],
  recipients: [{ id: 'customer-1', name: 'Ada' }],
  canCreate: true,
  canManage: false,
  userId: 'manager',
};
const okView = (data: unknown) =>
  new Response(JSON.stringify({ data }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
const readClient = (transport: unknown) =>
  createNativeFollowupClient(
    {
      privateBaseUrl: 'http://127.0.0.1:44994',
      timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
    },
    transport as Parameters<typeof createNativeFollowupClient>[1],
  );

afterEach(() => vi.unstubAllEnvs());

describe('native Sales customer follow-up transport', () => {
  it('forwards create and change to the exact native paths', async () => {
    const transport = vi
      .fn()
      .mockResolvedValueOnce(ok({ id: 'followup-key-0001', version: 1, status: 'open' }))
      .mockResolvedValueOnce(ok({ id: 'followup-1', version: 2, status: 'open' }));
    const client = createNativeFollowupClient(
      {
        privateBaseUrl: 'http://127.0.0.1:44994',
        timeoutMs: 1000,
        holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
      },
      transport,
    );
    expect(
      await client.create(incoming(), actor, create, 'followup-key-0001'),
    ).toEqual({ id: 'followup-key-0001', version: 1, status: 'open' });
    const [method, url, headers, body] = transport.mock.calls[0];
    expect(method).toBe('POST');
    expect(url.toString()).toBe(
      'http://127.0.0.1:44994/api/v1/holdings/acme/customer-followups',
    );
    expect(headers.get('idempotency-key')).toBe('followup-key-0001');
    expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
    expect(JSON.parse(new TextDecoder().decode(body))).toEqual(create);

    await client.change(
      incoming(),
      actor,
      'followup-1',
      { id: 'followup-1', ...change },
      'followup-key-0002',
    );
    expect(transport.mock.calls[1][1].toString()).toBe(
      'http://127.0.0.1:44994/api/v1/holdings/acme/customer-followups/followup-1',
    );
    expect(JSON.parse(new TextDecoder().decode(transport.mock.calls[1][3]))).toEqual(change);
  });

  it('strictly validates create and change bodies', () => {
    expect(customerFollowupCreateInput(create)).toEqual(create);
    expect(customerFollowupChangeInput(change)).toEqual(change);
    expect(customerFollowupChangeInput({ action: 'complete', expectedVersion: 2, reason: 'Recorded outcome' })).toEqual({
      action: 'complete',
      expectedVersion: 2,
      reason: 'Recorded outcome',
    });
    expect(customerFollowupChangeInput({ id: 'followup-1', ...change })).toEqual(change);
    expect(
      customerFollowupChangeInput({
        id: 'followup-1',
        action: 'complete',
        expectedVersion: 2,
        reason: 'Recorded outcome',
      }),
    ).toEqual({ action: 'complete', expectedVersion: 2, reason: 'Recorded outcome' });
    for (const invalid of [
      null,
      { ...create, expectedVersion: 2 },
      { ...create, dueDate: '2026-02-30' },
      { ...create, nextAction: 'x' },
      { ...create, extra: true },
    ]) {
      let error: unknown;
      try {
        customerFollowupCreateInput(invalid);
      } catch (caught) {
        error = caught;
      }
      expect(error).toBeInstanceOf(NativeFollowupError);
      expect((error as NativeFollowupError).code).toBe('CUSTOMER_FOLLOWUP_REQUEST_INVALID');
    }
    for (const invalid of [
      { action: 'complete', expectedVersion: 1, reason: 'Recorded outcome', ownerId: 'x' },
      { action: 'reassign', expectedVersion: 1, reason: 'Recorded outcome' },
      { action: 'unknown', expectedVersion: 1, reason: 'Recorded outcome' },
      { id: 'followup-1', action: 'complete', expectedVersion: 1, reason: 'Recorded outcome', ownerId: 'x' },
      { id: 'followup-1', action: 'reassign', expectedVersion: 1, reason: 'Recorded outcome' },
      { id: 'followup-1', ...change, extra: true },
      { id: 'a/b', ...change },
      { id: 42, ...change },
      { id: '', action: 'complete', expectedVersion: 1, reason: 'Recorded outcome' },
    ]) {
      let error: unknown;
      try {
        customerFollowupChangeInput(invalid);
      } catch (caught) {
        error = caught;
      }
      expect(error).toBeInstanceOf(NativeFollowupError);
    }
  });

  it('fails closed on foreign hosts, context drift, invalid receipts and owner errors', async () => {
    const client = (response: Response) =>
      createNativeFollowupClient(
        {
          privateBaseUrl: 'http://127.0.0.1:44994',
          timeoutMs: 1000,
          holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
        },
        vi.fn().mockResolvedValue(response),
      );
    await expect(
      client(ok({ id: 'followup-1', version: 1, status: 'open' })).create(
        incoming({ host: 'other.example.com' }),
        actor,
        create,
        'followup-key-0001',
      ),
    ).rejects.toMatchObject({ code: 'NATIVE_SALES_FOLLOWUPS_AUTHORITY_INVALID' });
    await expect(
      client(
        new Response(JSON.stringify({ data: { id: 'followup-1', version: 1, status: 'open' }, context: { ...context, revision: 8 } }), {
          status: 200,
          headers: { 'content-type': 'application/json' },
        }),
      ).create(incoming(), actor, create, 'followup-key-0001'),
    ).rejects.toMatchObject({ code: 'NATIVE_SALES_FOLLOWUPS_CONTEXT_CHANGED' });
    await expect(
      client(ok({ id: 'followup-1', version: 0, status: 'open' })).create(
        incoming(),
        actor,
        create,
        'followup-key-0001',
      ),
    ).rejects.toMatchObject({ code: 'NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID' });
    await expect(
      client(
        new Response(JSON.stringify({ error: { code: 'CUSTOMER_FOLLOWUP_OWNER_REQUIRED', message: 'Synthetic owner error.' } }), {
          status: 403,
          headers: { 'content-type': 'application/json' },
        }),
      ).change(incoming(), actor, 'followup-1', change, 'followup-key-0002'),
    ).rejects.toMatchObject({ code: 'CUSTOMER_FOLLOWUP_OWNER_REQUIRED', status: 403 });
    await expect(
      client(ok({ id: 'followup-1', version: 2, status: 'open' })).change(
        incoming(),
        actor,
        'followup-1',
        { id: 'followup-2', ...change },
        'followup-key-0002',
      ),
    ).rejects.toMatchObject({ code: 'CUSTOMER_FOLLOWUP_REQUEST_INVALID' });
  });

  it('reads the workspace with a bodyless GET and route.ts forwarder headers', async () => {
    const purchase = { newWork: false, settleExisting: true, history: true, revision: 'r1' };
    const transport = vi
      .fn()
      .mockResolvedValueOnce(okView(view))
      .mockResolvedValueOnce(okView({ ...view, order: null, purchase }));
    const client = readClient(transport);
    expect(await client.workspace(incoming(), actor, 'order-1')).toEqual(view);
    const [method, url, headers, body] = transport.mock.calls[0];
    expect(method).toBe('GET');
    expect(url.toString()).toBe(
      'http://127.0.0.1:44994/api/v1/holdings/acme/customer-followups?orderId=order-1',
    );
    expect(headers.get('idempotency-key')).toBeNull();
    expect(headers.get('content-type')).toBeNull();
    expect(headers.get('x-erpx-context-company')).toBe('company');
    expect(headers.get('x-erpx-context-user')).toBe('manager');
    expect(headers.get('x-erpx-workspace-branch')).toBeNull();
    expect(headers.get('x-erpx-workspace-department')).toBeNull();
    expect(headers.get('cookie')).toBe('__Host-erpx-product=session');
    expect(body.byteLength).toBe(0);

    const scoped = { ...actor, branchId: 'branch-1', departmentId: 'dept-1' };
    expect(await client.workspace(incoming(), scoped)).toMatchObject({ purchase });
    expect(transport.mock.calls[1][1].toString()).toBe(
      'http://127.0.0.1:44994/api/v1/holdings/acme/customer-followups',
    );
    expect(transport.mock.calls[1][2].get('x-erpx-workspace-branch')).toBe('branch-1');
    expect(transport.mock.calls[1][2].get('x-erpx-workspace-department')).toBe('dept-1');
  });

  it('fails closed on workspace context drift, invalid views and bad order ids', async () => {
    const drifted = readClient(vi.fn().mockResolvedValue(okView({ ...view, userId: 'other' })));
    let drift: unknown;
    try {
      await drifted.workspace(incoming(), actor, 'order-1');
    } catch (caught) {
      drift = caught;
    }
    expect(drift).toBeInstanceOf(NativeFollowupError);
    expect(nativeFollowupFailure(drift)).toMatchObject({ status: 409, code: 'WORK_CONTEXT_CHANGED' });

    for (const invalid of [
      { ...view, extra: true },
      { ...view, items: {} },
      { ...view, canCreate: 'yes' },
      { ...view, purchase: { history: true } },
      { ...view, userId: '' },
    ]) {
      await expect(
        readClient(vi.fn().mockResolvedValue(okView(invalid))).workspace(incoming(), actor),
      ).rejects.toMatchObject({ code: 'NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID' });
    }
    await expect(
      readClient(
        vi.fn().mockResolvedValue(
          new Response(JSON.stringify({ data: view, context }), {
            status: 200,
            headers: { 'content-type': 'application/json' },
          }),
        ),
      ).workspace(incoming(), actor),
    ).rejects.toMatchObject({ code: 'NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID' });
    await expect(
      readClient(vi.fn().mockResolvedValue(okView(view))).workspace(
        incoming({ host: 'other.example.com' }),
        actor,
      ),
    ).rejects.toMatchObject({ code: 'NATIVE_SALES_FOLLOWUPS_AUTHORITY_INVALID' });

    const transport = vi.fn().mockResolvedValue(okView(view));
    for (const bad of ['', 'a/b', 'a?b']) {
      await expect(readClient(transport).workspace(incoming(), actor, bad)).rejects.toMatchObject({
        code: 'CUSTOMER_FOLLOWUP_REQUEST_INVALID',
      });
    }
    expect(transport).not.toHaveBeenCalled();
  });

  it('passes owner errors through on reads and fails closed without configuration', async () => {
    await expect(
      readClient(
        vi.fn().mockResolvedValue(
          new Response(JSON.stringify({ error: { code: 'PACKAGE_REQUIRED', message: 'Synthetic.' } }), {
            status: 403,
            headers: { 'content-type': 'application/json' },
          }),
        ),
      ).workspace(incoming(), actor, 'order-1'),
    ).rejects.toMatchObject({ code: 'PACKAGE_REQUIRED', status: 403 });

    const saved = process.env.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG;
    delete process.env.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG;
    try {
      const workActor = actor as unknown as Parameters<
        typeof nativeCustomerFollowupWorkspaceRead
      >[0];
      await expect(
        nativeCustomerFollowupWorkspaceRead(workActor, 'order-1', incoming()),
      ).rejects.toMatchObject({ status: 503, code: 'NATIVE_SALES_FOLLOWUPS_UNAVAILABLE' });
    } finally {
      if (saved !== undefined) process.env.ERPX_NATIVE_SALES_FOLLOWUPS_CONFIG = saved;
    }
  });

  it('reads the detail with a bodyless GET on the by-id path', async () => {
    const detail = {
      row: { id: 'followup-1', status: 'open', owner_id: 'manager', owner_eligible: 1 },
      history: [{ id: 'event-1', version: 1, action: 'created' }],
      recipients: [{ id: 'manager', name: 'Ada Manager' }],
      canComplete: true,
      canManage: false,
    };
    const purchase = { newWork: false, settleExisting: true, history: true, revision: 'r1' };
    const transport = vi
      .fn()
      .mockResolvedValueOnce(okView(detail))
      .mockResolvedValueOnce(okView({ ...detail, purchase }));
    const client = readClient(transport);
    expect(await client.detail(incoming(), actor, 'followup-1')).toEqual(detail);
    const [method, url, headers, body] = transport.mock.calls[0];
    expect(method).toBe('GET');
    expect(url.toString()).toBe(
      'http://127.0.0.1:44994/api/v1/holdings/acme/customer-followups/followup-1',
    );
    expect(headers.get('idempotency-key')).toBeNull();
    expect(headers.get('content-type')).toBeNull();
    expect(headers.get('x-erpx-context-company')).toBe('company');
    expect(headers.get('x-erpx-context-user')).toBe('manager');
    expect(body.byteLength).toBe(0);
    expect(await client.detail(incoming(), actor, 'followup-1')).toMatchObject({ purchase });

    for (const invalid of [
      { ...detail, extra: true },
      { ...detail, row: null },
      { ...detail, history: {} },
      { ...detail, recipients: [{ id: 'manager' }] },
      { ...detail, canComplete: 'yes' },
      { ...detail, purchase: { history: true } },
    ]) {
      await expect(
        readClient(vi.fn().mockResolvedValue(okView(invalid))).detail(incoming(), actor, 'followup-1'),
      ).rejects.toMatchObject({ code: 'NATIVE_SALES_FOLLOWUPS_RESPONSE_INVALID' });
    }
    const badTransport = vi.fn().mockResolvedValue(okView(detail));
    for (const bad of ['', 'a/b', 'a?b']) {
      await expect(readClient(badTransport).detail(incoming(), actor, bad)).rejects.toMatchObject({
        code: 'CUSTOMER_FOLLOWUP_REQUEST_INVALID',
      });
    }
    expect(badTransport).not.toHaveBeenCalled();
    await expect(
      readClient(
        vi.fn().mockResolvedValue(
          new Response(JSON.stringify({ error: { code: 'CUSTOMER_FOLLOWUP_NOT_FOUND', message: 'Synthetic.' } }), {
            status: 404,
            headers: { 'content-type': 'application/json' },
          }),
        ),
      ).detail(incoming(), actor, 'followup-1'),
    ).rejects.toMatchObject({ code: 'CUSTOMER_FOLLOWUP_NOT_FOUND', status: 404 });
  });

  it('maps owner codes without collapsing conflict truth', () => {
    expect(
      nativeFollowupFailure(new NativeFollowupError('CONFLICT', 409)),
    ).toMatchObject({ status: 409 });
    expect(
      nativeFollowupFailure(new NativeFollowupError('NATIVE_SALES_FOLLOWUPS_UNAVAILABLE', 502)),
    ).toMatchObject({ status: 503 });
    expect(
      nativeFollowupFailure(new NativeFollowupError('NATIVE_SALES_FOLLOWUPS_CONTEXT_CHANGED')),
    ).toMatchObject({ status: 409, code: 'WORK_CONTEXT_CHANGED' });
    expect(nativeFollowupFailure(new Error('unrelated'))).toBeUndefined();
  });
});
