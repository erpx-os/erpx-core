import { createServer } from 'node:http';
import { expect, it } from 'vitest';
import { proxyNativeApi } from '../../../scripts/local/native-api-proxy';
import { holdingNativeCutoverPath } from '../../../scripts/local/native-cutover-routes';

const endpoint = '/api/v1/holdings/acme/crm/leads';
const actorContext = {
  userId: 'current-user',
  holdingId: 'h001',
  companyId: 'current-company',
  assignmentId: 'current-assignment',
  revision: 7,
  assignmentVersion: 3,
};
const stamps = {
  'x-erpx-context-company': 'current-company',
  'x-erpx-context-assignment': 'current-assignment',
  'x-erpx-context-revision': '7',
  'x-erpx-context-assignment-version': '3',
};

async function listen(server: ReturnType<typeof createServer>) {
  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const address = server.address();
  if (!address || typeof address === 'string') throw Error('Expected a test TCP listener');
  return new URL(`http://127.0.0.1:${address.port}`);
}

async function close(server: ReturnType<typeof createServer>) {
  await new Promise<void>((resolve, reject) => {
    server.close(error => error ? reject(error) : resolve());
    server.closeAllConnections();
  });
}

it('routes CRM POSTs as crm-command and refuses unstamped or stale writes before the owner', async () => {
  expect(holdingNativeCutoverPath(endpoint, 'acme', 'POST')).toBe('crm-command');
  expect(holdingNativeCutoverPath('/api/v1/holdings/acme/crm/activities', 'acme', 'POST')).toBe('crm-command');
  expect(holdingNativeCutoverPath(endpoint, 'acme', 'GET')).toBeUndefined();

  const calls: Array<{ method?: string; path?: string; body: string; revision?: string | string[]; company?: string | string[]; assignment?: string | string[]; assignmentVersion?: string | string[] }> = [];
  const owner = createServer((req, res) => {
    if (req.url?.startsWith('/internal/session-context?')) {
      res.setHeader('content-type', 'application/json');
      res.end(JSON.stringify({ data: actorContext }));
      return;
    }
    let body = '';
    req.setEncoding('utf8').on('data', chunk => { body += chunk; });
    req.on('end', () => {
      calls.push({
        method: req.method, path: req.url, body,
        revision: req.headers['x-erpx-context-revision'],
        company: req.headers['x-erpx-context-company'],
        assignment: req.headers['x-erpx-context-assignment'],
        assignmentVersion: req.headers['x-erpx-context-assignment-version'],
      });
      res.setHeader('content-type', 'application/json');
      if (req.headers['x-erpx-context-revision'] === undefined) {
        res.writeHead(422, { 'cache-control': 'private, no-store' });
        res.end(JSON.stringify({ error: { code: 'CRM_CONTEXT_REQUIRED', message: 'Use the current work revision and assignment.' } }));
        return;
      }
      res.writeHead(200, { 'cache-control': 'private, no-store' });
      res.end(JSON.stringify({ data: { id: 'lead-lane586-fixture', version: 1 } }));
    });
  });
  const base = await listen(owner);
  const gateway = createServer((req, res) => void proxyNativeApi({ base, req, res, url: endpoint, contextGuard: 'crm-command' }));
  try {
    const ingress = await listen(gateway);
    const body = '{"title":"lane586 fixture"}';

    const stale = await fetch(new URL(endpoint, ingress), {
      method: 'POST',
      headers: { cookie: 'session=fixture', 'content-type': 'application/json', ...stamps, 'x-erpx-context-revision': '106' },
      body,
    });
    expect(stale.status).toBe(409);
    expect(await stale.json()).toMatchObject({ error: { code: 'WORK_CONTEXT_CHANGED' } });
    expect(calls).toEqual([]);

    const forged = await fetch(new URL(endpoint, ingress), {
      method: 'POST',
      headers: { cookie: 'session=fixture', 'content-type': 'application/json', ...stamps, 'x-erpx-context-assignment': 'forged-assignment' },
      body,
    });
    expect(forged.status).toBe(409);
    expect(await forged.json()).toMatchObject({ error: { code: 'WORK_CONTEXT_CHANGED' } });
    expect(calls).toEqual([]);

    const anonymous = await fetch(new URL(endpoint, ingress), { method: 'POST', body });
    expect(anonymous.status).toBe(401);
    expect(await anonymous.json()).toMatchObject({ error: { code: 'UNAUTHENTICATED' } });
    expect(calls).toEqual([]);

    const unstamped = await fetch(new URL(endpoint, ingress), {
      method: 'POST',
      headers: { cookie: 'session=fixture', 'content-type': 'application/json' },
      body,
    });
    expect(unstamped.status).toBe(422);
    expect(await unstamped.json()).toMatchObject({ error: { code: 'CRM_CONTEXT_REQUIRED' } });
    expect(calls).toEqual([{
      method: 'POST', path: endpoint, body,
      revision: undefined, company: undefined, assignment: undefined, assignmentVersion: undefined,
    }]);

    const current = await fetch(new URL(endpoint, ingress), {
      method: 'POST',
      headers: { cookie: 'session=fixture', 'content-type': 'application/json', ...stamps },
      body,
    });
    expect(current.status).toBe(200);
    expect(await current.json()).toMatchObject({ data: { id: 'lead-lane586-fixture', version: 1 } });
    expect(calls[1]).toMatchObject({
      method: 'POST', path: endpoint, body,
      revision: '7', company: 'current-company', assignment: 'current-assignment', assignmentVersion: '3',
    });
  } finally {
    await close(gateway);
    await close(owner);
  }
});
