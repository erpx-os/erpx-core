import { createServer } from 'node:http';
import { expect, it } from 'vitest';
import { proxyNativeApi } from '../../../scripts/local/native-api-proxy';

const endpoint = '/api/v1/holdings/acme/stock-transit';
const actorContext = {
  userId: 'server-user',
  holdingId: 'h001',
  companyId: 'server-company',
  assignmentId: 'server-assignment',
  revision: 7,
  assignmentVersion: 3,
  branchSlug: null,
  departmentSlug: null,
  modules: ['inventory', 'supply'],
};
const sessionStamps = {
  'x-erpx-context-user': 'server-user',
  'x-erpx-context-company': 'server-company',
  'x-erpx-context-holding': 'h001',
  'x-erpx-context-assignment': 'server-assignment',
  'x-erpx-context-revision': '7',
  'x-erpx-context-assignment-version': '3',
  'x-erpx-context-modules': 'inventory,supply',
};
const forgedStamps = {
  'x-erpx-context-user': 'forged-user',
  'x-erpx-context-company': 'forged-company',
  'x-erpx-context-holding': 'forged-holding',
  'x-erpx-context-assignment': 'forged-assignment',
  'x-erpx-context-revision': '99',
  'x-erpx-context-assignment-version': '99',
  'x-erpx-context-permissions': 'inventory.admin',
  'x-erpx-context-modules': 'forged-module',
  'x-erpx-context-role': 'forged-role',
  'x-erpx-workspace-branch': 'forged-branch',
  'x-erpx-workspace-department': 'forged-department',
};

type Captured = { method?: string; path?: string; headers: Record<string, string | string[] | undefined> };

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

async function fixture() {
  const calls: Captured[] = [];
  const hints: Array<string | string[] | undefined> = [];
  let sessionFailure: { status: number; body: string } | null = null;
  const owner = createServer((req, res) => {
    res.setHeader('content-type', 'application/json');
    if (req.url?.startsWith('/internal/session-context?')) {
      hints.push(req.headers['x-erpx-requested-company']);
      if (sessionFailure) {
        res.writeHead(sessionFailure.status);
        res.end(sessionFailure.body);
        return;
      }
      res.end(JSON.stringify({ data: actorContext }));
      return;
    }
    req.resume();
    calls.push({ method: req.method, path: req.url, headers: { ...req.headers } });
    res.writeHead(200, { 'cache-control': 'private, no-store' });
    res.end(JSON.stringify({ data: [] }));
  });
  const base = await listen(owner);
  const gateway = createServer((req, res) => void proxyNativeApi({ base, req, res, url: endpoint, directHoldingResource: 'stock-transit' }));
  const ingress = await listen(gateway);
  return {
    ingress,
    calls,
    hints,
    failSession(status: number, body: string) { sessionFailure = { status, body }; },
    async closeAll() {
      await close(gateway);
      await close(owner);
    },
  };
}

function stampsOf(call: Captured | undefined) {
  return Object.fromEntries(Object.keys(sessionStamps).map(key => [key, call?.headers[key]]));
}

it('resolves the Dioxus requested-company hint through the session and never forwards it as authority', async () => {
  const { ingress, calls, hints, closeAll } = await fixture();
  try {
    const switched = await fetch(new URL(endpoint, ingress), {
      headers: { cookie: 'session=fixture', accept: 'application/json', 'x-erpx-requested-company': 'selected-company', 'x-erpx-context-user': 'forged-user', 'x-erpx-context-holding': 'forged-holding', 'x-erpx-context-permissions': 'inventory.admin', 'x-erpx-context-role': 'forged-role' },
    });
    expect(switched.status).toBe(200);
    expect(hints).toEqual(['selected-company']);
    expect(calls).toHaveLength(1);
    expect(stampsOf(calls[0])).toEqual(sessionStamps);
    expect(calls[0]?.headers['x-erpx-requested-company']).toBeUndefined();
    expect(calls[0]?.headers['x-erpx-context-permissions']).toBeUndefined();
    expect(calls[0]?.headers['x-erpx-context-role']).toBeUndefined();
    expect(calls[0]?.headers['x-erpx-workspace-branch']).toBeUndefined();
    expect(calls[0]?.headers['x-erpx-workspace-department']).toBeUndefined();
  } finally {
    await closeAll();
  }
});

it('denies forged stamps with 409 WORK_CONTEXT_CHANGED and zero upstream calls', async () => {
  const { ingress, calls, closeAll } = await fixture();
  try {
    const forged = await fetch(new URL(endpoint, ingress), {
      headers: { cookie: 'session=fixture', accept: 'application/json', ...forgedStamps },
    });
    expect(forged.status).toBe(409);
    expect(await forged.json()).toMatchObject({ error: { code: 'WORK_CONTEXT_CHANGED' } });
    expect(calls).toHaveLength(0);
  } finally {
    await closeAll();
  }
});

it('serves matching stamps with session-derived upstream headers', async () => {
  const { ingress, calls, closeAll } = await fixture();
  try {
    const matching = await fetch(new URL(endpoint, ingress), {
      headers: { cookie: 'session=fixture', accept: 'application/json', ...sessionStamps },
    });
    expect(matching.status).toBe(200);
    expect(calls).toHaveLength(1);
    expect(stampsOf(calls[0])).toEqual(sessionStamps);
  } finally {
    await closeAll();
  }
});

it('requires a cookie and makes zero upstream calls when anonymous', async () => {
  const { ingress, calls, closeAll } = await fixture();
  try {
    const anonymous = await fetch(new URL(endpoint, ingress), { headers: { accept: 'application/json' } });
    expect(anonymous.status).toBe(401);
    expect(await anonymous.json()).toMatchObject({ error: { code: 'UNAUTHENTICATED' } });
    expect(calls).toHaveLength(0);
  } finally {
    await closeAll();
  }
});

it('propagates typed session errors for an invalid cookie with zero upstream calls', async () => {
  const { ingress, calls, closeAll, failSession } = await fixture();
  try {
    const sentinel = JSON.stringify({ error: { code: 'UNAUTHENTICATED', message: 'Sentinel session expired ZX-0213.' } });
    failSession(401, sentinel);
    const invalid = await fetch(new URL(endpoint, ingress), {
      headers: { cookie: 'session=invalid', accept: 'application/json' },
    });
    expect(invalid.status).toBe(401);
    const body = await invalid.text();
    expect(body).toBe(sentinel);
    expect(JSON.parse(body)).toMatchObject({ error: { code: 'UNAUTHENTICATED' } });
    expect(calls).toHaveLength(0);
  } finally {
    await closeAll();
  }
});
