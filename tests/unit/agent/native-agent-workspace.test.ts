import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const { nativeRequestMock, headersHolder } = vi.hoisted(() => ({
  nativeRequestMock: vi.fn(),
  headersHolder: {
    current: new Headers({ host: 'acme.jesadakorn.com', cookie: 'device=synthetic-test' }),
  },
}));

vi.mock('@erpx/platform-runtime-server/public/native-http', () => ({
  nativeRequest: nativeRequestMock,
}));
vi.mock('next/headers', () => ({
  headers: async () => headersHolder.current,
}));

import type { WorkContext } from '@erpx/identity-access-server/public/authorization';
import {
  nativeAgentEvidenceRecordFromActor,
  nativeAgentWorkspaceFromActor,
} from '../../../modules/agent/server/src/public/native-agent-workspace';

const actor: WorkContext = {
  userId: 'user',
  name: 'Owner',
  email: 'owner@example.test',
  assignmentId: 'assignment',
  role: 'holding_owner',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  holdingId: 'holding',
  holdingSlug: 'acme',
  holdingName: 'Acme',
  scope: { kind: 'holding', holdingId: 'holding', holdingSlug: 'acme', holdingName: 'Acme', companyId: 'company' },
  assignmentScope: 'holding',
  authority: { sessionId: 'session', revision: 3, assignmentVersion: 7 },
  inherited: false,
  modules: ['agent'],
  assignments: [],
  workspaces: [],
};

const config = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:8199',
  timeoutMs: 1000,
  holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'holding' }],
});

const workspace = {
  agents: [], versions: [], pools: [], assignments: [], invocations: [],
  people: [], members: [], poolHistory: [], sessions: [],
};

type Call = { url: URL; headers: Headers; body: string };

let calls: Call[] = [];
let nextResponse: () => Response = () => json(workspace);

const json = (data: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify({ data }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
    ...init,
  });

beforeEach(() => {
  calls = [];
  nextResponse = () => json(workspace);
  headersHolder.current = new Headers({ host: 'acme.jesadakorn.com', cookie: 'device=synthetic-test' });
  process.env.ERPX_NATIVE_AGENT_WORKSPACE_CONFIG = config;
  nativeRequestMock.mockImplementation(async (url: URL, init: { headers: Record<string, string>; body: string }) => {
    calls.push({ url, headers: new Headers(init.headers), body: init.body });
    return nextResponse();
  });
});

afterAll(() => {
  delete process.env.ERPX_NATIVE_AGENT_WORKSPACE_CONFIG;
});

describe('native Agent workspace read client', () => {
  it('dispatches the workspace read to the mounted private route with bounded identity', async () => {
    expect(await nativeAgentWorkspaceFromActor(actor, false)).toEqual(workspace);
    expect(calls[0]!.headers.get('cookie')).toBe('device=synthetic-test');
    headersHolder.current = new Headers({ host: 'northstar.jesadakorn.com', cookie: 'device=synthetic-test' });
    await expect(nativeAgentWorkspaceFromActor(actor, false))
      .rejects.toMatchObject({ status: 403 });
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url.pathname).toBe('/api/v1/holdings/acme/agent/workspace-read');
    expect(calls[0]!.headers.get('host')).toBe('acme.jesadakorn.com');
    expect(calls[0]!.headers.get('x-erpx-context-company')).toBe('company');
    expect(calls[0]!.headers.get('x-erpx-context-revision')).toBe('3');
    expect(JSON.parse(calls[0]!.body)).toEqual({ kind: 'workspace', includeEvidence: false });
  });

  it('dispatches the evidence record read with an allow-listed kind and bounded id', async () => {
    const record = { row: { id: 'ai-evidence-t', turn_id: 't' }, sessionData: null };
    nextResponse = () => json(record);
    expect(await nativeAgentEvidenceRecordFromActor(actor, 'agent_invocation', 'ai-evidence-t')).toEqual(record);
    expect(JSON.parse(calls[0]!.body)).toEqual({
      kind: 'record', recordKind: 'agent_invocation', id: 'ai-evidence-t',
    });
    await expect(nativeAgentEvidenceRecordFromActor(actor, 'other' as 'agent_invocation', 'id'))
      .rejects.toMatchObject({ status: 422 });
    await expect(nativeAgentEvidenceRecordFromActor(actor, 'agent_session', 'bad\nid'))
      .rejects.toMatchObject({ status: 422 });
  });

  it('fails closed on a wrong Holding, non-200 response and malformed payload', async () => {
    await expect(nativeAgentWorkspaceFromActor({ ...actor, holdingId: 'other' }))
      .rejects.toMatchObject({ status: 503 });

    nextResponse = () => new Response(JSON.stringify({ error: { code: 'AGENT_WORKSPACE_READ_UNAVAILABLE' } }), {
      status: 503, headers: { 'content-type': 'application/json' },
    });
    await expect(nativeAgentWorkspaceFromActor(actor)).rejects.toMatchObject({ status: 503 });

    nextResponse = () => json({ agents: [] });
    await expect(nativeAgentWorkspaceFromActor(actor)).rejects.toMatchObject({ status: 503 });
  });

  it('rejects a non-loopback private base URL', async () => {
    process.env.ERPX_NATIVE_AGENT_WORKSPACE_CONFIG = JSON.stringify({
      privateBaseUrl: 'http://example.com:8199', timeoutMs: 1000,
      holdings: [{ origin: 'https://acme.jesadakorn.com', holdingSlug: 'acme', holdingId: 'holding' }],
    });
    await expect(nativeAgentWorkspaceFromActor(actor))
      .rejects.toMatchObject({ code: 'NATIVE_AGENT_WORKSPACE_CONFIG_INVALID' });
  });

  it('keeps the workspace client and its error owner-local (no longer exported)', () => {
    const source = readFileSync(
      resolve(__dirname, '../../../modules/agent/server/src/public/native-agent-workspace.ts'),
      'utf8',
    );
    expect(source).not.toContain('export class NativeAgentWorkspaceError');
    expect(source).not.toContain('export function createNativeAgentWorkspaceClient');
    expect(source).toContain('function createNativeAgentWorkspaceClient(');
    expect(source).toContain('export async function nativeAgentWorkspaceFromActor(');
    expect(source).toContain('export async function nativeAgentEvidenceRecordFromActor(');
  });
});
