import { describe, it, expect, vi, beforeEach } from 'vitest';
vi.mock('server-only', () => ({}));
const nativeRequestMock = vi.hoisted(() => ({ request: vi.fn() }));
vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({ nativeRequest: nativeRequestMock.request }));
import {
  nativeRefundCommand,
  nativeRefundFinanceCommand,
  nativeRefundSettleCommand,
  nativeStripeRefundApproveCommand,
  REFUND_CONTEXT_CONFIG_KEY,
} from '../../../modules/pms/server/src/adapters/native-refund-command';

type NativeRefundCommandTransport = (
  url: URL,
  init: Readonly<{ method: string; headers: Record<string, string>; body: string }>,
  timeoutMs: number,
) => Promise<Response>;

const config = (overrides: Record<string, unknown> = {}) =>
  JSON.stringify({
    privateBaseUrl: 'http://127.0.0.1:44994',
    timeoutMs: 1000,
    holdings: [{ origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' }],
    ...overrides,
  });

const incoming = () =>
  new Headers({ host: 'acme.example.com', cookie: '__Host-erpx-session=session' });

const json = (status: number, value: unknown) =>
  new Response(JSON.stringify(value), { status, headers: { 'content-type': 'application/json' } });

const useTransport = (transport: NativeRefundCommandTransport, overrides: Record<string, unknown> = {}) => {
  nativeRequestMock.request.mockReset();
  nativeRequestMock.request.mockImplementation(transport);
  process.env[REFUND_CONTEXT_CONFIG_KEY] = config(overrides);
};

beforeEach(() => {
  useTransport(async () => json(200, { data: {} }));
});

describe('native PMS refund-command transport', () => {
  it('posts retry to the Rust booking-refunds route and returns only id/state', async () => {
    const calls: Array<{ url: URL; body: string; headers: Record<string, string> }> = [];
    const transport: NativeRefundCommandTransport = async (url, init) => {
      calls.push({ url, body: init.body, headers: init.headers });
      return json(200, { data: { id: 'req-1', state: 'approved', amountMinor: 2000, effects: { postings: [], documents: [] } }, context: {} });
    };
    useTransport(transport);
    await expect(nativeRefundCommand(incoming(), 'h001', 'retry', 'req-1', 'Stripe confirmed failure')).resolves.toEqual({ id: 'req-1', state: 'approved' });
    expect(String(calls[0]!.url)).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/pms/booking-refunds');
    expect(JSON.parse(calls[0]!.body)).toEqual({ action: 'retry', id: 'req-1', reason: 'Stripe confirmed failure' });
    expect(calls[0]!.headers.host).toBe('acme.example.com');
    expect(calls[0]!.headers.origin).toBe('https://acme.example.com');
    expect(calls[0]!.headers.cookie).toContain('__Host-erpx-session');
  });

  it('fails closed when the Rust provider is unavailable (503)', async () => {
    const transport: NativeRefundCommandTransport = async () =>
      json(503, { error: { code: 'PMS_REFUND_UNAVAILABLE', message: 'The native Stripe refund provider is unavailable.' } });
    useTransport(transport);
    await expect(nativeRefundCommand(incoming(), 'h001', 'recover-receipt', 'req-1', 'Recover original receipt')).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_PMS_REFUND_COMMAND_UNAVAILABLE',
    });
  });

  it('passes through bounded Rust 4xx conflicts', async () => {
    const transport: NativeRefundCommandTransport = async () =>
      json(409, { error: { code: 'PMS_REFUND_RETRY_UNAVAILABLE', message: 'An independent PMS reviewer must select a failed provider refund' } });
    useTransport(transport);
    await expect(nativeRefundCommand(incoming(), 'h001', 'retry', 'req-1', 'Stripe confirmed failure')).rejects.toMatchObject({
      status: 409,
      code: 'PMS_REFUND_RETRY_UNAVAILABLE',
    });
  });

  it('rejects short recovery reasons with the retained TS codes before any transport', async () => {
    const transport: NativeRefundCommandTransport = vi.fn(async () => json(200, { data: { id: 'x', state: 'approved' } }));
    useTransport(transport);
    await expect(nativeRefundCommand(incoming(), 'h001', 'retry', 'req-1', 'no')).rejects.toMatchObject({ status: 422, code: 'PMS_REFUND_RETRY_INPUT' });
    await expect(nativeRefundCommand(incoming(), 'h001', 'recover-receipt', 'req-1', 'no')).rejects.toMatchObject({ status: 422, code: 'PMS_RECEIPT_RECOVERY_INPUT' });
    expect(transport).not.toHaveBeenCalled();
  });

  it('fails closed without configuration, on unknown holding, and on reserved ports', async () => {
    const previous = process.env[REFUND_CONTEXT_CONFIG_KEY];
    try {
      delete process.env[REFUND_CONTEXT_CONFIG_KEY];
      await expect(nativeRefundCommand(incoming(), 'h001', 'retry', 'req-1', 'Stripe confirmed failure')).rejects.toMatchObject({
        code: 'NATIVE_PMS_REFUND_COMMAND_CONFIGURATION_REQUIRED',
      });
      const transport: NativeRefundCommandTransport = vi.fn(async () => json(200, { data: { id: 'x', state: 'approved' } }));
      useTransport(transport);
      await expect(nativeRefundCommand(incoming(), 'h999', 'retry', 'req-1', 'Stripe confirmed failure')).rejects.toMatchObject({ status: 503 });
      expect(transport).not.toHaveBeenCalled();
      useTransport(transport, { privateBaseUrl: 'http://127.0.0.1:3100' });
      await expect(nativeRefundCommand(incoming(), 'h001', 'retry', 'req-1', 'Stripe confirmed failure')).rejects.toMatchObject({ status: 503, code: 'NATIVE_PMS_REFUND_COMMAND_CONFIGURATION_INVALID' });
    } finally {
      if (previous === undefined) delete process.env[REFUND_CONTEXT_CONFIG_KEY];
      else process.env[REFUND_CONTEXT_CONFIG_KEY] = previous;
    }
  });

  it('posts approve without a reason and returns only id/state (effects stripped)', async () => {
    const calls: Array<{ body: string }> = [];
    const transport: NativeRefundCommandTransport = async (_url, init) => {
      calls.push({ body: init.body });
      return json(200, { data: { id: 'req-1', state: 'approved', effects: { postings: [1], documents: [] } }, context: {} });
    };
    useTransport(transport);
    await expect(nativeRefundCommand(incoming(), 'h001', 'approve', 'req-1')).resolves.toEqual({ id: 'req-1', state: 'approved' });
    expect(JSON.parse(calls[0]!.body)).toEqual({ action: 'approve', id: 'req-1' });
  });

  it('posts settle with optional now and validates every outcome in the array', async () => {
    const calls: Array<{ body: string }> = [];
    const transport: NativeRefundCommandTransport = async (_url, init) => {
      calls.push({ body: init.body });
      return json(200, { data: [{ id: 'req-1', state: 'succeeded' }, { id: 'req-2', state: 'processing' }], context: {} });
    };
    useTransport(transport);
    await expect(nativeRefundSettleCommand(incoming(), 'h001', 'req-1', 1234)).resolves.toEqual([
      { id: 'req-1', state: 'succeeded' },
      { id: 'req-2', state: 'processing' },
    ]);
    expect(JSON.parse(calls[0]!.body)).toEqual({ action: 'settle', id: 'req-1', now: 1234 });
    useTransport(async () => json(200, { data: [], context: {} }));
    await expect(nativeRefundSettleCommand(incoming(), 'h001', 'req-9')).resolves.toEqual([]);
  });

  it('settle fails closed on the Rust PMS_REFUND_UNAVAILABLE 503 and rejects bad now before transport', async () => {
    useTransport(async () => json(503, { error: { code: 'PMS_REFUND_UNAVAILABLE', message: 'The native Stripe refund provider is unavailable.' } }));
    await expect(nativeRefundSettleCommand(incoming(), 'h001', 'req-1')).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_PMS_REFUND_COMMAND_UNAVAILABLE',
    });
    const transport: NativeRefundCommandTransport = vi.fn(async () => json(200, { data: [] }));
    useTransport(transport);
    await expect(nativeRefundSettleCommand(incoming(), 'h001', 'req-1', -1)).rejects.toMatchObject({ status: 422, code: 'PMS_REFUND_COMMAND_INVALID' });
    await expect(nativeRefundSettleCommand(incoming(), 'h001', 'req-1', 1.5)).rejects.toMatchObject({ status: 422 });
    expect(transport).not.toHaveBeenCalled();
    useTransport(async () => json(200, { data: { id: 'req-1', state: 'succeeded' } }));
    await expect(nativeRefundSettleCommand(incoming(), 'h001', 'req-1')).rejects.toMatchObject({ status: 503, code: 'NATIVE_PMS_REFUND_COMMAND_RESPONSE_INVALID' });
  });

  it('env-bound settle fails closed without configuration (no success path)', async () => {
    const previous = process.env[REFUND_CONTEXT_CONFIG_KEY];
    try {
      delete process.env[REFUND_CONTEXT_CONFIG_KEY];
      await expect(nativeRefundSettleCommand(incoming(), 'h001', 'req-1')).rejects.toMatchObject({
        status: 503,
        code: 'NATIVE_PMS_REFUND_COMMAND_CONFIGURATION_REQUIRED',
      });
    } finally {
      if (previous === undefined) delete process.env[REFUND_CONTEXT_CONFIG_KEY];
      else process.env[REFUND_CONTEXT_CONFIG_KEY] = previous;
    }
  });

  it('posts counter-Stripe approve to the stripe-refunds route and returns only id/state', async () => {
    const calls: Array<{ url: URL; body: string }> = [];
    const transport: NativeRefundCommandTransport = async (url, init) => {
      calls.push({ url, body: init.body });
      return json(200, { data: { id: 'pay-1', state: 'approved', effects: { postings: [1] } }, context: {} });
    };
    useTransport(transport);
    await expect(nativeStripeRefundApproveCommand(incoming(), 'h001', 'pay-1')).resolves.toEqual({ id: 'pay-1', state: 'approved' });
    expect(String(calls[0]!.url)).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/pms/stripe-refunds');
    expect(JSON.parse(calls[0]!.body)).toEqual({ action: 'approve', id: 'pay-1' });
  });

  it('env-bound Stripe approve fails closed without configuration (no TS fallback)', async () => {
    const previous = process.env[REFUND_CONTEXT_CONFIG_KEY];
    try {
      delete process.env[REFUND_CONTEXT_CONFIG_KEY];
      await expect(nativeStripeRefundApproveCommand(incoming(), 'h001', 'pay-1')).rejects.toMatchObject({
        status: 503,
        code: 'NATIVE_PMS_REFUND_COMMAND_CONFIGURATION_REQUIRED',
      });
    } finally {
      if (previous === undefined) delete process.env[REFUND_CONTEXT_CONFIG_KEY];
      else process.env[REFUND_CONTEXT_CONFIG_KEY] = previous;
    }
  });

  it('posts finance to the booking-refunds route and maps camelCase rows to the snake_case screen shape', async () => {
    const calls: Array<{ url: URL; body: string }> = [];
    const transport: NativeRefundCommandTransport = async (url, init) => {
      calls.push({ url, body: init.body });
      return json(200, {
        data: [
          { id: 'req-1', paymentId: 'pay-1', propertyId: 'prop-1', amountMinor: 2000, status: 'refund_review', refundState: 'requested', lastError: null, reason: 'Guest asked', createdAt: 3, needsReceiptRecovery: true },
          { id: 'req-2', paymentId: 'pay-2', propertyId: 'prop-1', amountMinor: 500, status: 'paid', refundState: 'succeeded', lastError: 'provider timeout', reason: 'Guest asked', createdAt: 4, needsReceiptRecovery: false },
        ],
        context: {},
      });
    };
    useTransport(transport);
    await expect(nativeRefundFinanceCommand(incoming(), 'h001')).resolves.toEqual([
      { id: 'req-1', payment_id: 'pay-1', property_id: 'prop-1', amount_minor: 2000, status: 'refund_review', refund_state: 'requested', last_error: null, reason: 'Guest asked', created_at: 3, needs_receipt_recovery: true },
      { id: 'req-2', payment_id: 'pay-2', property_id: 'prop-1', amount_minor: 500, status: 'paid', refund_state: 'succeeded', last_error: 'provider timeout', reason: 'Guest asked', created_at: 4, needs_receipt_recovery: false },
    ]);
    expect(String(calls[0]!.url)).toBe('http://127.0.0.1:44994/api/v1/holdings/acme/pms/booking-refunds');
    expect(JSON.parse(calls[0]!.body)).toEqual({ action: 'finance' });
    await nativeRefundFinanceCommand(incoming(), 'h001', 1234);
    expect(JSON.parse(calls[1]!.body)).toEqual({ action: 'finance', now: 1234 });
    useTransport(async () => json(200, { data: [], context: {} }));
    await expect(nativeRefundFinanceCommand(incoming(), 'h001')).resolves.toEqual([]);
  });

  it('finance fails closed on malformed rows, non-array data and over-limit lists', async () => {
    useTransport(async () => json(200, { data: [{ id: 'req-1', paymentId: 'pay-1' }] }));
    await expect(nativeRefundFinanceCommand(incoming(), 'h001')).rejects.toMatchObject({ status: 503, code: 'NATIVE_PMS_REFUND_COMMAND_RESPONSE_INVALID' });
    useTransport(async () => json(200, { data: { id: 'req-1' } }));
    await expect(nativeRefundFinanceCommand(incoming(), 'h001')).rejects.toMatchObject({ status: 503, code: 'NATIVE_PMS_REFUND_COMMAND_RESPONSE_INVALID' });
    const row = { id: 'req-1', paymentId: 'pay-1', propertyId: 'prop-1', amountMinor: 2000, status: 'paid', refundState: 'requested', lastError: null, reason: 'Guest asked', createdAt: 3, needsReceiptRecovery: false };
    useTransport(async () => json(200, { data: Array.from({ length: 101 }, () => row) }));
    await expect(nativeRefundFinanceCommand(incoming(), 'h001')).rejects.toMatchObject({ status: 503, code: 'NATIVE_PMS_REFUND_COMMAND_RESPONSE_INVALID' });
  });

  it('finance rejects bad now and unknown holding before transport; env-bound finance fails closed without configuration', async () => {
    const transport: NativeRefundCommandTransport = vi.fn(async () => json(200, { data: [] }));
    useTransport(transport);
    await expect(nativeRefundFinanceCommand(incoming(), 'h001', -1)).rejects.toMatchObject({ status: 422, code: 'PMS_REFUND_COMMAND_INVALID' });
    await expect(nativeRefundFinanceCommand(incoming(), 'h999')).rejects.toMatchObject({ status: 503 });
    expect(transport).not.toHaveBeenCalled();
    const previous = process.env[REFUND_CONTEXT_CONFIG_KEY];
    try {
      delete process.env[REFUND_CONTEXT_CONFIG_KEY];
      await expect(nativeRefundFinanceCommand(incoming(), 'h001')).rejects.toMatchObject({
        status: 503,
        code: 'NATIVE_PMS_REFUND_COMMAND_CONFIGURATION_REQUIRED',
      });
    } finally {
      if (previous === undefined) delete process.env[REFUND_CONTEXT_CONFIG_KEY];
      else process.env[REFUND_CONTEXT_CONFIG_KEY] = previous;
    }
  });

  it('fails closed on a malformed success payload', async () => {
    const transport: NativeRefundCommandTransport = async () => json(200, { data: { id: 'req-1' } });
    useTransport(transport);
    await expect(nativeRefundCommand(incoming(), 'h001', 'retry', 'req-1', 'Stripe confirmed failure')).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_PMS_REFUND_COMMAND_RESPONSE_INVALID',
    });
  });
});
