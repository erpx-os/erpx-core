import { createServer } from 'node:http';
import { expect, it } from 'vitest';
import { proxyNativeApi } from '../../../scripts/local/native-api-proxy';
import { holdingNativeCutoverPath } from '../../../scripts/local/native-cutover-routes';

const endpoint = '/api/v1/holdings/acme/posts/post-1/reaction';
const actorContext = {
  userId: 'current-user',
  companyId: 'current-company',
  assignmentId: 'current-assignment',
  revision: 7,
  assignmentVersion: 3,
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

it('routes PUT reaction/follow to the native Social owner while guarding an explicit context', async () => {
  for (const suffix of ['reaction', 'follow'] as const) {
    expect(holdingNativeCutoverPath(`/api/v1/holdings/acme/posts/post-1/${suffix}`, 'acme', 'PUT')).toBe('social');
    expect(holdingNativeCutoverPath(`/api/v1/holdings/acme/posts/post-1/${suffix}`, 'acme', 'GET')).toBeUndefined();
  }

  const calls: Array<{ method?: string; path?: string; body: string }> = [];
  const owner = createServer((req, res) => {
    if (req.url?.startsWith('/internal/session-context?')) {
      res.setHeader('content-type', 'application/json');
      res.end(JSON.stringify({ data: actorContext }));
      return;
    }
    let body = '';
    req.setEncoding('utf8').on('data', chunk => { body += chunk; });
    req.on('end', () => {
      calls.push({ method: req.method, path: req.url, body });
      res.writeHead(200, { 'content-type': 'application/json', 'cache-control': 'private, no-store' });
      res.end(JSON.stringify({ data: { active: true } }));
    });
  });
  const base = await listen(owner);
  const gateway = createServer((req, res) => void proxyNativeApi({ base, req, res, contextGuard: 'social' }));
  try {
    const ingress = await listen(gateway);
    const stale = await fetch(new URL(endpoint, ingress), {
      method: 'PUT',
      headers: { cookie: 'session=fixture', 'x-erpx-context-revision': '6' },
      body: '{"active":true}',
    });
    expect(stale.status).toBe(409);
    expect(await stale.json()).toMatchObject({ error: { code: 'WORK_CONTEXT_CHANGED' } });
    expect(calls).toEqual([]);

    const anonymous = await fetch(new URL(endpoint, ingress), { method: 'PUT', body: '{"active":true}' });
    expect(anonymous.status).toBe(401);
    expect(await anonymous.json()).toMatchObject({ error: { code: 'UNAUTHENTICATED' } });
    expect(calls).toEqual([]);

    const current = await fetch(new URL(endpoint, ingress), {
      method: 'PUT',
      headers: { cookie: 'session=fixture', 'x-erpx-context-revision': '7' },
      body: '{"active":true}',
    });
    expect(current.status).toBe(200);
    await current.arrayBuffer();
    expect(calls).toEqual([{ method: 'PUT', path: endpoint, body: '{"active":true}' }]);
  } finally {
    await close(gateway);
    await close(owner);
  }
});
