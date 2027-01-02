import { createServer } from 'node:http';
import { expect, it } from 'vitest';
import { proxyNativeApi } from '../../../scripts/local/native-api-proxy';

const endpoint = '/api/v1/holdings/acme/procurement-rfqs';
const actorContext = {
  userId: 'server-user',
  holdingId: 'h001',
  companyId: 'server-company',
  assignmentId: 'server-assignment',
  revision: 7,
  assignmentVersion: 3,
  branchSlug: null,
  departmentSlug: null,
  modules: ['procurement'],
};
const permissions = ['commerce.read', 'commerce.purchase'];
const expiresAt = 1798301935306;
const workContext = (valid: boolean) => ({
  valid,
  userId: 'server-user',
  companyId: 'server-company',
  branchId: null,
  departmentId: null,
  expiresAt,
  selection: { assignmentId: 'server-assignment', assignmentVersion: 3, revision: 7, expiresAt },
  context: { expiresAt, modules: ['procurement'], iam: { permissions } },
});
const expectedStamps = {
  'x-erpx-context-user': 'server-user',
  'x-erpx-context-company': 'server-company',
  'x-erpx-context-assignment': 'server-assignment',
  'x-erpx-context-revision': '7',
  'x-erpx-context-assignment-version': '3',
  'x-erpx-context-permissions': 'commerce.read,commerce.purchase',
  'x-erpx-context-expires-at': String(expiresAt),
  'x-erpx-context-branch-id': '-',
  'x-erpx-context-department-id': '-',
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

it('forwards the complete server-derived RFQ stamp set and never client stamps', async () => {
  const calls: Array<{ method?: string; path?: string; headers: Record<string, string | string[] | undefined> }> = [];
  let workValid = true;
  const owner = createServer((req, res) => {
    res.setHeader('content-type', 'application/json');
    if (req.url?.startsWith('/internal/session-context?')) {
      res.end(JSON.stringify({ data: actorContext }));
      return;
    }
    if (req.url?.includes('/field-service/work-roles/context')) {
      res.end(JSON.stringify({ data: workContext(workValid) }));
      return;
    }
    let body = '';
    req.setEncoding('utf8').on('data', chunk => { body += chunk; });
    req.on('end', () => {
      calls.push({ method: req.method, path: req.url, headers: { ...req.headers } });
      res.writeHead(200, { 'cache-control': 'private, no-store' });
      res.end(JSON.stringify({ data: { rfqs: [] } }));
    });
  });
  const base = await listen(owner);
  const gateway = createServer((req, res) => void proxyNativeApi({ base, req, res, url: endpoint, directHoldingResource: 'procurement-rfqs' }));
  try {
    const ingress = await listen(gateway);
    const forged = Object.fromEntries(Object.keys(expectedStamps).map(key => [key, 'forged-value']));

    const signed = await fetch(new URL(endpoint, ingress), {
      method: 'POST',
      headers: { cookie: 'session=fixture', 'content-type': 'application/json', 'idempotency-key': 'rfq-fixture-1', ...forged },
      body: '{"title":"fixture"}',
    });
    expect(signed.status).toBe(200);
    expect(calls).toHaveLength(1);
    expect(Object.fromEntries(Object.keys(expectedStamps).map(key => [key, calls[0]?.headers[key]]))).toEqual(expectedStamps);

    const listed = await fetch(new URL(endpoint, ingress), { headers: { cookie: 'session=fixture', accept: 'application/json' } });
    expect(listed.status).toBe(200);
    expect(calls).toHaveLength(2);
    expect(Object.fromEntries(Object.keys(expectedStamps).map(key => [key, calls[1]?.headers[key]]))).toEqual(expectedStamps);

    const anonymous = await fetch(new URL(endpoint, ingress), { headers: { accept: 'application/json' } });
    expect(anonymous.status).toBe(401);
    expect(await anonymous.json()).toMatchObject({ error: { code: 'PROCUREMENT_RFQ_UNAUTHENTICATED' } });
    expect(calls).toHaveLength(2);

    workValid = false;
    const stale = await fetch(new URL(endpoint, ingress), { headers: { cookie: 'session=fixture', accept: 'application/json' } });
    expect(stale.status).toBe(401);
    expect(await stale.json()).toMatchObject({ error: { code: 'PROCUREMENT_RFQ_UNAUTHENTICATED' } });
    expect(calls).toHaveLength(2);
  } finally {
    await close(gateway);
    await close(owner);
  }
});
