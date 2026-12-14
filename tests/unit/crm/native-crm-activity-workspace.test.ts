import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { createServer, type IncomingMessage, type Server, type ServerResponse } from 'node:http';
import { resolve } from 'node:path';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
vi.mock('next/headers', () => ({
  headers: async () =>
    new Headers({ host: 'acme.example.test', cookie: '__Host-erpx-product=session' }),
}));
import {
  nativeCrmActivityWork,
  nativeCrmActivityWorkspace,
} from '../../../modules/crm/server/src/adapters/native-activity-workspace';
import { crmWork } from '../../../modules/crm/server/src/adapters/leads';

const config = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:44997',
  timeoutMs: 1000,
  holdings: [
    {
      origin: 'https://acme.example.test',
      holdingSlug: 'acme',
      holdingId: 'h001',
      companyId: 'company',
    },
  ],
});
const actor = {
  userId: 'user',
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  assignmentId: 'assignment',
  role: 'owner',
  assignmentScope: 'holding',
  scope: { kind: 'holding' },
  authority: { revision: 7, assignmentVersion: 3 },
  modules: ['crm'],
  iam: { permissions: ['commerce.read', 'commerce.sales'] },
} as any;
const context = {
  userId: 'user',
  holdingId: 'h001',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  branchSlug: null,
  departmentSlug: null,
  assignmentId: 'assignment',
  assignmentVersion: 3,
  revision: 7,
  role: 'owner',
  assignmentScopeKind: 'holding',
  modules: ['crm'],
  permissions: ['commerce.read', 'commerce.sales'],
  expiresAt: 9_007_199_254_740_991,
};
const row = {
  id: 'activity-1',
  company_id: 'company',
  lead_id: 'lead-1',
  activity_type: 'call',
  subject: 'Call the customer',
  details: 'Discuss scope',
  owner_id: 'user',
  due_date: '2026-11-20',
  status: 'open',
  outcome: null,
  version: 1,
  created_by: 'user',
  created_at: 1,
  updated_at: 2,
  lead_title: 'Lead',
  lead_status: 'open',
  lead_stage: null,
  branch_id: 'branch',
  department_id: null,
  owner_name: 'User',
  owner_eligible: 1,
  ownerEligible: true,
  canComplete: true,
  canManage: false,
  canChange: true,
};
const workspaceData = {
  lead: { id: 'lead-1', title: 'Lead', status: 'open', stage: null, version: 1 },
  items: [row],
  canCreate: true,
  canManage: false,
  history: [{ action: 'create', version: 1 }],
  recipients: [{ id: 'user', name: 'User' }],
  purchase: { newWork: true, settleExisting: true, history: true, revision: '7' },
};
const workData = [
  {
    id: 'activity-1',
    type: 'crm_activity',
    title: 'CRM activity · Call the customer',
    detail: 'Discuss scope',
    href: '/crm/lead-1#crm-activities',
    status: 'open',
    updatedAt: 2,
    queue: 'todo',
    responsibleQueue: 'User',
    nextAction: 'Call the customer',
    dueAt: 1_795_132_800_000,
    blocker: null,
    relationships: ['assigned'],
  },
];
type Responder = (req: IncomingMessage, res: ServerResponse) => void;
const reply =
  (status: number, body: string): Responder =>
  (_req, res) => {
    res.writeHead(status, { 'content-type': 'application/json' });
    res.end(body);
  };
const okReply = (data: unknown): Responder => reply(200, JSON.stringify({ data, context }));
let server: Server;
let responder: Responder = reply(500, '{}');
let lastRequest: { url: string; headers: IncomingMessage['headers'] } | undefined;
const unavailable = { status: 503, code: 'NATIVE_CRM_ACTIVITY_WORKSPACE_UNAVAILABLE' };

beforeAll(async () => {
  server = createServer((req, res) => {
    lastRequest = { url: req.url ?? '', headers: req.headers };
    responder(req, res);
  });
  await new Promise<void>((resolveListen) => server.listen(0, '127.0.0.1', resolveListen));
  const { port } = server.address() as { port: number };
  process.env.ERPX_NATIVE_CRM_ACTIVITY_WORKSPACE_CONFIG = JSON.stringify({
    ...JSON.parse(config),
    privateBaseUrl: `http://127.0.0.1:${port}`,
  });
  process.env.ERPX_NATIVE_CRM_WORK_CONFIG = JSON.stringify({
    privateBaseUrl: `http://127.0.0.1:${port}`,
    timeoutMs: 1000,
  });
});

afterAll(async () => {
  delete process.env.ERPX_NATIVE_CRM_ACTIVITY_WORKSPACE_CONFIG;
  delete process.env.ERPX_NATIVE_CRM_WORK_CONFIG;
  server.closeAllConnections?.();
  await new Promise<void>((resolveClose) => server.close(() => resolveClose()));
});

describe('native CRM activity workspace strict client', () => {
  it('forwards the registered Holding, session and CAS context and validates workspace', async () => {
    responder = okReply(workspaceData);
    lastRequest = undefined;
    const result = await nativeCrmActivityWorkspace(actor, 'lead-1');
    expect(result.lead.id).toBe('lead-1');
    expect(result.items[0].activity_type).toBe('call');
    expect(result.purchase?.revision).toBe('7');
    const url = new URL(lastRequest!.url, 'http://127.0.0.1');
    expect(url.pathname).toBe('/api/v1/holdings/acme/crm/activities');
    expect(url.searchParams.get('leadId')).toBe('lead-1');
    expect(lastRequest!.headers.host).toBe('acme.example.test');
    expect(lastRequest!.headers.cookie).toBe('__Host-erpx-product=session');
    expect(lastRequest!.headers['x-erpx-context-company']).toBe('company');
    expect(lastRequest!.headers['x-erpx-context-revision']).toBe('7');
  });

  it('requests the work route without query and accepts optional canAct', async () => {
    responder = okReply([{ ...workData[0], canAct: false }]);
    lastRequest = undefined;
    const result = await nativeCrmActivityWork(actor);
    const url = new URL(lastRequest!.url, 'http://127.0.0.1');
    expect(url.pathname).toBe('/api/v1/holdings/acme/crm/activities/work');
    expect(url.search).toBe('');
    expect(result[0].canAct).toBe(false);
  });

  it.each([
    ['extra item field', { ...workspaceData, items: [{ ...row, unexpected: 1 }] }],
    ['missing recipients', { ...workspaceData, recipients: undefined }],
    ['wrong lead id', { ...workspaceData, lead: { ...workspaceData.lead, id: 'other' } }],
    ['cross-company row', { ...workspaceData, items: [{ ...row, company_id: 'other' }] }],
  ])('rejects %s without falling back', async (_name, data) => {
    responder = okReply(data);
    await expect(nativeCrmActivityWorkspace(actor, 'lead-1')).rejects.toMatchObject(unavailable);
  });

  it('rejects a changed context and a non-200 reply', async () => {
    responder = reply(
      200,
      JSON.stringify({ data: workspaceData, context: { ...context, revision: 9 } }),
    );
    await expect(nativeCrmActivityWorkspace(actor, 'lead-1')).rejects.toMatchObject({
      status: 409,
      code: 'WORK_CONTEXT_CHANGED',
    });
    responder = reply(503, '{}');
    await expect(nativeCrmActivityWork(actor)).rejects.toMatchObject(unavailable);
  });

  it('fails closed on invalid configuration', async () => {
    const valid = process.env.ERPX_NATIVE_CRM_ACTIVITY_WORKSPACE_CONFIG;
    try {
      process.env.ERPX_NATIVE_CRM_ACTIVITY_WORKSPACE_CONFIG = JSON.stringify({
        ...JSON.parse(config),
        privateBaseUrl: 'http://127.0.0.1:3100',
      });
      await expect(nativeCrmActivityWorkspace(actor, 'lead-1')).rejects.toMatchObject(unavailable);
      process.env.ERPX_NATIVE_CRM_ACTIVITY_WORKSPACE_CONFIG = JSON.stringify({
        privateBaseUrl: 'nope',
      });
      await expect(nativeCrmActivityWorkspace(actor, 'lead-1')).rejects.toMatchObject(unavailable);
    } finally {
      process.env.ERPX_NATIVE_CRM_ACTIVITY_WORKSPACE_CONFIG = valid;
    }
  });
});

describe('native CRM work adapter (GET crm/work authority)', () => {
  const workPayload = [
    {
      id: 'lead-1',
      type: 'crm_lead',
      title: 'Lead · Deal',
      detail: 'Brief',
      href: '/crm/lead-1',
      status: 'open',
      updatedAt: 100,
      queue: 'todo',
      canAct: true,
      responsibleQueue: 'Owner Name',
      nextAction: 'Qualify customer needs or record disqualification',
      dueAt: 42,
      blocker: null,
      relationships: ['assigned'],
    },
    {
      id: 'act-1',
      type: 'crm_activity',
      title: 'CRM activity · Call',
      detail: 'Discuss',
      href: '/crm/lead-1#crm-activities',
      status: 'open',
      updatedAt: 2,
      queue: 'todo',
      responsibleQueue: 'Owner Name',
      nextAction: 'Call',
      dueAt: 7,
      blocker: null,
      relationships: ['assigned'],
    },
  ];

  it('requests the native work route and preserves the canAct presence asymmetry', async () => {
    // GET crm/work returns the bare WorkItem array (no data/context envelope).
    responder = reply(200, JSON.stringify(workPayload));
    lastRequest = undefined;
    const result = await crmWork(actor);
    expect(result).toHaveLength(2);
    expect(result[0].canAct).toBe(true);
    expect('canAct' in result[1]).toBe(false);
    const url = new URL(lastRequest!.url, 'http://127.0.0.1');
    expect(url.pathname).toBe('/api/v1/holdings/acme/crm/work');
    expect(url.search).toBe('');
    expect(lastRequest!.headers.host).toBe('acme.example.test');
    expect(lastRequest!.headers.cookie).toBe('__Host-erpx-product=session');
    expect(lastRequest!.headers['x-erpx-context-company']).toBe('company');
    expect(lastRequest!.headers['x-erpx-context-revision']).toBe('7');
  });

  it('rejects an invalid native reply without any TypeScript merge fallback', async () => {
    responder = reply(200, JSON.stringify([{ ...workPayload[0], unexpected: 1 }]));
    await expect(crmWork(actor)).rejects.toMatchObject({
      status: 503,
      code: 'NATIVE_CRM_WORK_RESPONSE_INVALID',
    });
  });

  it('fails closed when the native work configuration is missing', async () => {
    const valid = process.env.ERPX_NATIVE_CRM_WORK_CONFIG;
    delete process.env.ERPX_NATIVE_CRM_WORK_CONFIG;
    try {
      await expect(crmWork(actor)).rejects.toMatchObject({
        status: 503,
        code: 'NATIVE_CRM_WORK_UNAVAILABLE',
      });
    } finally {
      process.env.ERPX_NATIVE_CRM_WORK_CONFIG = valid;
    }
  });

  it('fails closed when the native work configuration is invalid', async () => {
    const valid = process.env.ERPX_NATIVE_CRM_WORK_CONFIG;
    process.env.ERPX_NATIVE_CRM_WORK_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:3100',
      timeoutMs: 1000,
    });
    try {
      await expect(crmWork(actor)).rejects.toMatchObject({
        status: 503,
        code: 'NATIVE_CRM_WORK_CONFIGURATION_INVALID',
      });
    } finally {
      process.env.ERPX_NATIVE_CRM_WORK_CONFIG = valid;
    }
  });

  it('returns an empty queue without a native request when commerce.read is absent', async () => {
    lastRequest = undefined;
    const denied = { ...actor, iam: { permissions: [] as string[] } };
    await expect(crmWork(denied as any)).resolves.toEqual([]);
    expect(lastRequest).toBeUndefined();
  });
});

/** Retirement guard for the integrated activity-workspace port. The five owner
 *  SELECTs now live only in the Rust adapter (byte-pinned by the
 *  crm_activity_workspace unit test); the replaced TS reader and its transport
 *  carry no SQL, no fallback and no new owner statements. */
describe('CRM activity workspace TS authority retirement', () => {
  const owner = resolve(__dirname, '../../../modules/crm/server/src');
  const src = (name: string) => readFileSync(resolve(owner, 'adapters', name), 'utf8');
  const sql = /SELECT\s|INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+[a-z_]+\s+SET/i;

  it('keeps the replaced reader and the native transport SQL-free', () => {
    expect(existsSync(resolve(owner, 'adapters', 'activities.ts'))).toBe(false);
    expect(src('native-activity-workspace.ts')).not.toMatch(sql);
  });

  it('routes both reads through the native client with no TypeScript fallback', () => {
    const transport = src('native-activity-workspace.ts');
    expect(existsSync(resolve(owner, 'adapters', 'activity_workspace.rs'))).toBe(true);
    expect(transport).toContain('export async function nativeCrmActivityWorkspace(');
    expect(transport).toContain('export async function nativeCrmActivityWork(');
    // The combined work queue is native GET crm/work authority now: the
    // TypeScript merge (lead items + activity work) is deleted from both
    // leads adapters, so neither file references the activity supply port.
    expect(src('leads.ts')).not.toContain('activityWork:async()=>nativeCrmActivityWork(a)');
    expect(src('leads.ts')).toContain('ERPX_NATIVE_CRM_WORK_CONFIG');
    expect(src('leads.ts')).toContain('/crm/work');
    // The work client rides the shared platform parser/transport: no local
    // configuration parser and no inline HTTP client remains in leads.ts.
    expect(src('leads.ts')).not.toContain('crmWorkConfig');
    expect(src('leads.ts')).not.toContain('node:http');
    expect(src('leads.ts')).toContain('nativeBaseConfiguration');
    expect(src('leads.ts')).toContain('nativeRequest');
    expect(
      readFileSync(resolve(owner, 'application', 'leads.ts'), 'utf8'),
    ).not.toContain('activityWork');
  });

  it('exports only the prod-called workspace surface', () => {
    const transport = src('native-activity-workspace.ts');
    expect(transport).toContain('export type NativeCrmActivityWorkspaceData');
    for (const dead of [
      'export type NativeCrmActivityPurchase',
      'export type NativeCrmActivityRow',
      'export type NativeCrmWorkItem',
      'export type NativeCrmActivityWorkspaceConfiguration',
      'export type NativeCrmActivityWorkspaceTransport',
      'export class NativeCrmActivityWorkspaceError',
      'export function nativeCrmActivityWorkspaceConfiguration(',
      'export function createNativeCrmActivityWorkspaceClient(',
    ])
      expect(transport).not.toContain(dead);
  });

  it('does not regrow owner TS statements past the integrated floor of 23', () => {
    let total = 0;
    for (const rel of readdirSync(owner, { recursive: true })) {
      if (!String(rel).endsWith('.ts')) continue;
      total +=
        readFileSync(resolve(owner, String(rel)), 'utf8').match(/SELECT /g)?.length ?? 0;
    }
    expect(total).toBeLessThanOrEqual(23);
  });
});
