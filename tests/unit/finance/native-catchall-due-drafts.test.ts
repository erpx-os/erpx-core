import { createServer, type RequestListener } from 'node:http';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

import { nativeDueDraftSchedule, nativeDueDraftDecide } from '../../../modules/finance/ui/src/adapters/server/native-due-draft';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const route = () => read('platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/finance/[...path]/route.ts');

const draftId = 'finance-due-draft-1';
const key = 'due-draft-key-1';
const env = 'ERPX_NATIVE_FINANCE_DUE_DRAFT_CONFIG';
const config = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`, timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.example.test', holdingSlug: 'acme', holdingId: 'h001' }],
});
const scheduleBody = { kind: 'billing', sourceId: 'contract-1', runOn: '2026-12-31', input: { billingRunId: 'run-1' }, reason: 'Schedule the billing draft' };
const decideBody = { expectedVersion: 1, reason: 'Retry the scheduled draft' };
const headers = {
  host: 'acme.example.test', origin: 'https://acme.example.test', cookie: 'opaque',
  'content-type': 'application/json', 'idempotency-key': key,
  'x-erpx-context-company': 'company',
};
const scheduleRequest = () => new Request(
  'https://acme.example.test/api/v1/holdings/acme/finance/due-drafts',
  { method: 'POST', headers, body: JSON.stringify(scheduleBody) },
);
const decideRequest = (action = 'retry', id = draftId) => new Request(
  `https://acme.example.test/api/v1/holdings/acme/finance/due-drafts/${id}/${action}`,
  { method: 'POST', headers, body: JSON.stringify(decideBody) },
);
const listen = async (handler: RequestListener) => {
  const server = createServer(handler);
  await new Promise<void>((resolveListen) => server.listen(0, '127.0.0.1', resolveListen));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('missing port');
  return { server, port: address.port };
};
const close = (server: ReturnType<typeof createServer>) =>
  new Promise<void>((resolveClose, rejectClose) => server.close((error) => (error ? rejectClose(error) : resolveClose())));
afterEach(() => vi.unstubAllEnvs());

describe('finance catch-all due-drafts POST cutover (OC347 step 1)', () => {
  it('fails closed with no TypeScript fallback; the TS schedule/decide arms and their imports are deleted', () => {
    expect(route()).toContain('const response=await nativeDueDraftSchedule(request.clone(),holdingSlug);');
    expect(route()).toContain('const response=await nativeDueDraftDecide(request.clone(),holdingSlug,parts[1],parts[2] as "retry"|"cancel");');
    expect(route()).toContain('The native Finance due-draft schedule service is unavailable.');
    expect(route()).toContain('The native Finance due-draft decision service is unavailable.');
    expect(route()).not.toContain('scheduleFinanceDraft(actor');
    expect(route()).not.toContain('decideFinanceDueDraft(actor');
    expect(route()).not.toContain('financeDueDraftSchema');
    expect(route()).not.toContain('financeDueDecisionSchema');
    // Scope guards: GET due-drafts workspace stays TS; OC329 neighbours stay.
    expect(route()).toContain('financeDueWorkspace(actor)');
    expect(route()).toContain('NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE');
    expect(route()).toContain('createPayment(actor');
  });

  it('pins the mounted and gated Rust due-draft routes and the absent gateway template', () => {
    const http = read('platform/composition/src/finance_due_draft_schedule_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/due-drafts"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/due-drafts/{id}/retry"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/finance/due-drafts/{id}/cancel"');
    expect(http).toContain('StatusCode::CREATED');
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('finance_due_draft_schedule_router(');
    // Gate admission (OC347 step 1a): own target set, three POST shapes and
    // both admission lists. This assert fails before the gate hunk lands.
    expect(pda).toContain('due_draft_targets: BTreeSet<(String, String)>');
    expect(pda).toContain('let finance_due_draft = match (');
    expect(pda).toContain('"due-drafts"');
    expect(pda).toContain('"retry" | "cancel"');
    expect(pda).toContain('|| finance_due_draft');
    expect(JSON.parse(read('scripts/local/native-api-paths.json')) as { holdingPaths: { method: string; path: string }[] }).toMatchObject({ holdingPaths: expect.arrayContaining([{ method: 'POST', path: 'finance/due-drafts' }]) });
    // The clients are declared Promise<Response> (never undefined) and
    // validate the exact Rust result shape per action.
    const client = read('modules/finance/ui/src/adapters/server/native-due-draft.ts');
    expect(client).toMatch(/nativeDueDraftSchedule\([\s\S]{0,200}?Promise<Response>/);
    expect(client).toMatch(/nativeDueDraftDecide\([\s\S]{0,200}?Promise<Response>/);
    expect(client).toContain('ERPX_NATIVE_FINANCE_DUE_DRAFT_CONFIG');
    expect(client).toContain('data.id !== `finance-due-${key}`');
    expect(client).toContain("action === 'retry' ? 'scheduled' : 'cancelled'");
  });

  it('always returns a Response for schedule/retry/cancel so no TS branch can execute', async () => {
    vi.unstubAllEnvs();
    delete process.env[env];
    for (const reply of [
      await nativeDueDraftSchedule(scheduleRequest(), 'acme'),
      await nativeDueDraftDecide(decideRequest('retry'), 'acme', draftId, 'retry'),
      await nativeDueDraftDecide(decideRequest('cancel'), 'acme', draftId, 'cancel'),
    ]) {
      expect(reply).toBeInstanceOf(Response);
      expect(reply.status).toBe(503);
      expect(await reply.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
    }

    const badDecide = await nativeDueDraftDecide(decideRequest('retry', 'a/b'), 'acme', 'a/b', 'retry');
    expect(badDecide.status).toBe(404);
    expect(await badDecide.json()).toMatchObject({ error: { code: 'NOT_FOUND' } });

    vi.stubEnv(env, config(43117));
    const unreachable = await nativeDueDraftSchedule(scheduleRequest(), 'acme');
    expect(unreachable).toBeInstanceOf(Response);
    expect(unreachable.status).toBe(503);
    expect(await unreachable.json()).toMatchObject({ error: { code: 'NATIVE_FINANCE_UNAVAILABLE' } });
  });

  it('posts the exact Rust due-drafts, retry and cancel routes over loopback', async () => {
    const seen: string[] = [];
    const bodies: string[] = [];
    const keys: Array<string | string[] | undefined> = [];
    const { server, port } = await listen((req, res) => {
      let chunk = '';
      req.setEncoding('utf8');
      req.on('data', (part: string) => { chunk += part; });
      req.on('end', () => {
        seen.push(`${req.method} ${req.url}`);
        bodies.push(chunk);
        keys.push(req.headers['idempotency-key']);
        res.writeHead(req.url === '/api/v1/holdings/acme/finance/due-drafts' ? 201 : 200, { 'content-type': 'application/json' });
        if (req.url === '/api/v1/holdings/acme/finance/due-drafts') {
          res.end(JSON.stringify({ data: { id: `finance-due-${key}`, status: 'scheduled', version: 1 } }));
        } else if (req.url?.endsWith('/cancel')) {
          res.end(JSON.stringify({ data: { id: draftId, status: 'cancelled', version: 2 } }));
        } else {
          res.end(JSON.stringify({ data: { id: draftId, status: 'scheduled', version: 2 } }));
        }
      });
    });
    try {
      vi.stubEnv(env, config(port));
      const scheduled = await nativeDueDraftSchedule(scheduleRequest(), 'acme');
      expect(scheduled.status).toBe(201);
      expect(await scheduled.json()).toEqual({ data: { id: `finance-due-${key}`, status: 'scheduled', version: 1 } });

      const retried = await nativeDueDraftDecide(decideRequest('retry'), 'acme', draftId, 'retry');
      expect(retried.status).toBe(200);
      expect(await retried.json()).toEqual({ data: { id: draftId, status: 'scheduled', version: 2 } });

      const cancelled = await nativeDueDraftDecide(decideRequest('cancel'), 'acme', draftId, 'cancel');
      expect(cancelled.status).toBe(200);
      expect(await cancelled.json()).toEqual({ data: { id: draftId, status: 'cancelled', version: 2 } });

      expect(seen).toEqual([
        'POST /api/v1/holdings/acme/finance/due-drafts',
        `POST /api/v1/holdings/acme/finance/due-drafts/${draftId}/retry`,
        `POST /api/v1/holdings/acme/finance/due-drafts/${draftId}/cancel`,
      ]);
      expect(bodies).toEqual([JSON.stringify(scheduleBody), JSON.stringify(decideBody), JSON.stringify(decideBody)]);
      expect(keys).toEqual([key, key, key]);
    } finally {
      await close(server);
    }
  });
});
