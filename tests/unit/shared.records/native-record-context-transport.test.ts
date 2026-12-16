import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, it, expect, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import {
  createNativeRecordDetailsClient,
  nativeRecordDetailsConfiguration,
  nativeRecordDetailsFailure,
} from '../../../modules/records/server/src/public/native-record-context';

type NativeRecordTransport = NonNullable<
  Parameters<typeof createNativeRecordDetailsClient>[1]
>;
type NativeRecordDetailsInput = Parameters<
  ReturnType<typeof createNativeRecordDetailsClient>['supplement']
>[2];
type NativeRecordsPageContext = Parameters<
  ReturnType<typeof createNativeRecordDetailsClient>['supplement']
>[1];
const capture = async (run: Promise<unknown>) =>
  run.then(
    () => { throw new Error('expected failure'); },
    (error: unknown) => error,
  );
const captureSync = (run: () => unknown) => {
  try {
    run();
  } catch (error) {
    return error;
  }
  throw new Error('expected failure');
};

const config = (overrides: Record<string, unknown> = {}) => ({
  privateBaseUrl: 'http://127.0.0.1:44994',
  timeoutMs: 1000,
  holdings: [
    { origin: 'https://acme.example.com', holdingSlug: 'acme', holdingId: 'h001' },
  ],
  ...overrides,
});

const actor: NativeRecordsPageContext = {
  userId: 'actor',
  holdingId: 'h001',
  holdingSlug: 'acme',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  assignmentId: 'assignment-actor',
  role: 'operations_manager',
  assignmentScope: 'holding',
  modules: ['operations', 'crm'],
  authority: { revision: 9, assignmentVersion: 3 },
  iam: { permissions: ['records.read', 'records.review'] },
};

const context = {
  userId: 'actor',
  holdingId: 'h001',
  companyId: 'company',
  branchId: null,
  departmentId: null,
  assignmentId: 'assignment-actor',
  assignmentVersion: 3,
  revision: 9,
  role: 'operations_manager',
  scopeKind: 'holding',
  modules: ['operations', 'crm'],
  permissions: ['records.read', 'records.review'],
  expiresAt: 9_007_199_254_740_991,
};

const data = {
  record: {
    moduleId: 'operations',
    id: 'rec-1',
    sectionId: 'overview',
    title: 'Service visit',
    description: 'Bounded record',
    status: 'draft',
    fields: [{ key: 'note', label: 'Note', type: 'text', value: 'first' }],
    version: 3,
    createdBy: 'maker',
    updatedAt: 500,
  },
  references: [
    {
      target_module: 'operations',
      target_id: 'rec-2',
      kind: 'dependsOn',
      ordinal: 0,
      title: 'Target record',
      version: 2,
      access: 'available',
    },
    {
      target_module: 'crm',
      target_id: 'party-1',
      kind: 'authoredWith',
      ordinal: 1,
      title: 'Unavailable record',
      version: 0,
      access: 'denied',
    },
  ],
  backlinks: [
    {
      host_module: 'operations',
      host_id: 'rec-3',
      kind: 'blocks',
      title: 'Host record',
      version: 3,
    },
  ],
  mentions: [
    { target_kind: 'person', target_id: 'user-1', target_label: 'Person One', created_at: 400 },
  ],
  suggestions: [
    {
      id: 'suggestion-1',
      field_key: 'note',
      proposed_value_json: '"next"',
      source_versions_json: '[{"record":"operations/rec-2","version":2}]',
      provenance_json: '{"provider_kind":"development"}',
      state: 'ready',
      created_at: 420,
    },
  ],
  history: [
    {
      from_status: 'draft',
      to_status: 'in_review',
      action: 'submit',
      note: 'Submitted',
      actor_id: 'maker',
      record_version: 2,
      created_at: 460,
    },
  ],
};

const incoming = (overrides: Record<string, string> = {}) =>
  new Headers({
    host: 'acme.example.com',
    cookie: '__Host-erpx-product=session',
    ...overrides,
  });

const input = { holdingSlug: 'acme', moduleId: 'operations', recordId: 'rec-1' };



const detail = {
  kind: 'workspace_record' as const,
  row: data.record,
  related: [{ kind: 'operations', id: 'rec-2' }],
  history: data.history,
  page: 1,
  hasNext: false,
};
const detailInput: NativeRecordDetailsInput = {
  holdingSlug: 'acme',
  moduleId: 'operations',
  recordId: 'rec-1',
};

function detailClient(body: unknown = { data: detail, context }, status = 200) {
  const calls: { url: URL; headers: Headers }[] = [];
  const transport: NativeRecordTransport = async (method, url, headers) => {
    calls.push({ url, headers });
    expect(method).toBe('GET');
    return new Response(JSON.stringify(body), {
      status,
      headers: { 'content-type': 'application/json' },
    });
  };
  return {
    calls,
    client: createNativeRecordDetailsClient(config() as never, transport),
  };
}

describe('native Records detail transport', () => {
  it('validates configuration and availability closed', () => {
    expect(nativeRecordDetailsConfiguration(JSON.stringify(config()))).toEqual(
      config() as never,
    );
    for (const value of [
      config({ privateBaseUrl: 'http://127.0.0.1:3100' }),
      config({ timeoutMs: 249 }),
      config({ holdings: [] }),
    ])
      expect(captureSync(() => createNativeRecordDetailsClient(value as never))).toMatchObject({
        name: 'NativeRecordDetailsError',
        code: 'NATIVE_RECORD_DETAILS_CONFIGURATION_INVALID',
      });
  });

  it('forwards the exact target, session and bounded detail page', async () => {
    const { calls, client: reader } = detailClient({
      data: { ...detail, page: 2 },
      context,
    });
    const value = await reader.supplement(incoming(), actor, {
      ...detailInput,
      page: 2,
    });
    expect(value.row.id).toBe('rec-1');
    expect(calls).toHaveLength(1);
    expect(calls[0]!.url.toString()).toBe(
      'http://127.0.0.1:44994/api/v1/holdings/acme/records/operations/rec-1/detail?page=2',
    );
    expect(calls[0]!.headers.get('host')).toBe('acme.example.com');
    expect(calls[0]!.headers.get('cookie')).toBe('__Host-erpx-product=session');
    expect(calls[0]!.headers.get('accept')).toBe('application/json');
  });

  it('rejects wrong host, changed context and unbounded identifiers before transport', async () => {
    for (const [expected, overrides, nextActor, nextInput] of [
      [
        'NATIVE_RECORD_DETAILS_AUTHORITY_INVALID',
        { host: 'other.example.com' },
        actor,
        detailInput,
      ],
      [
        'NATIVE_RECORD_DETAILS_CONTEXT_CHANGED',
        {},
        { ...actor, holdingSlug: 'other' },
        detailInput,
      ],
      [
        'NATIVE_RECORD_DETAILS_REQUEST_INVALID',
        {},
        actor,
        { ...detailInput, moduleId: '../operations' },
      ],
      [
        'NATIVE_RECORD_DETAILS_REQUEST_INVALID',
        {},
        actor,
        { ...detailInput, recordId: 'rec/1' },
      ],
      [
        'NATIVE_RECORD_DETAILS_REQUEST_INVALID',
        {},
        actor,
        { ...detailInput, page: 0 },
      ],
      [
        'NATIVE_RECORD_DETAILS_REQUEST_INVALID',
        {},
        actor,
        { ...detailInput, page: 100_001 },
      ],
    ] as const) {
      const { calls, client: reader } = detailClient();
      await expect(
        reader.supplement(incoming(overrides), nextActor, nextInput as NativeRecordDetailsInput),
      ).rejects.toMatchObject({ code: expected });
      expect(calls).toHaveLength(0);
    }
  });

  it('rejects foreign, paginated and unbounded owner details', async () => {
    const mutations: unknown[] = [
      { ...detail, row: { ...detail.row, id: 'rec-2' } },
      { ...detail, row: { ...detail.row, moduleId: 'crm' } },
      { ...detail, page: 2 },
      { ...detail, kind: 'other' },
      { ...detail, extra: true },
      {
        ...detail,
        related: [detail.related[0], detail.related[0]],
      },
      {
        ...detail,
        related: Array.from({ length: 51 }, (_, index) => ({
          kind: 'operations',
          id: `rec-${index}`,
        })),
      },
      { ...detail, history: Array.from({ length: 21 }, () => data.history[0]) },
      { ...detail, history: [{ ...data.history[0], action: 'delete' }] },
      { ...detail, hasNext: 'yes' },
    ];
    for (const value of mutations) {
      const { client: reader } = detailClient({ data: value, context });
      await expect(reader.supplement(incoming(), actor, detailInput)).rejects.toMatchObject({
        code: 'NATIVE_RECORD_DETAILS_RESPONSE_INVALID',
      });
    }
    const { client: reader } = detailClient({
      data: detail,
      context: { ...context, companyId: 'foreign' },
    });
    await expect(reader.supplement(incoming(), actor, detailInput)).rejects.toMatchObject({
      code: 'NATIVE_RECORD_CONTEXT_CONTEXT_CHANGED',
    });
  });

  it('maps owner failures without falling back', async () => {
    for (const [status, code] of [
      [404, 'NOT_FOUND'],
      [403, 'PERMISSION_REQUIRED'],
      [409, 'WORK_CONTEXT_CHANGED'],
      [422, 'RECORD_DETAILS_PAGE_INVALID'],
      [503, 'RECORDS_DETAILS_CONFIGURATION_INVALID'],
    ] as const) {
      const { client: reader } = detailClient(
        { error: { code, message: 'Synthetic owner failure.' } },
        status,
      );
      await expect(reader.supplement(incoming(), actor, detailInput)).rejects.toMatchObject({
        code,
        status,
      });
      expect(nativeRecordDetailsFailure(new Error(code))).toBeUndefined();
    }
    const { client: changedReader } = detailClient();
    expect(
      nativeRecordDetailsFailure(
        await capture(
          changedReader.supplement(incoming(), { ...actor, holdingSlug: 'other' }, detailInput),
        ),
      ),
    ).toMatchObject({ status: 409, code: 'WORK_CONTEXT_CHANGED' });
    expect(
      nativeRecordDetailsFailure(
        captureSync(() => createNativeRecordDetailsClient(config({ holdings: [] }) as never)),
      ),
    ).toMatchObject({ status: 503, code: 'NATIVE_RECORD_DETAILS_UNAVAILABLE' });
    const { client: invalidReader } = detailClient();
    expect(
      nativeRecordDetailsFailure(
        await capture(
          invalidReader.supplement(incoming(), actor, {
            ...detailInput,
            moduleId: '../operations',
          }),
        ),
      ),
    ).toMatchObject({ status: 422, code: 'RECORD_TARGET_REQUIRED' });
  });

  it('retires the test-only context exports to internal symbols', () => {
    const source = readFileSync(
      resolve(__dirname, '../../../modules/records/server/src/public/native-record-context.ts'),
      'utf8',
    );
    expect(source).not.toContain('nativeRecordContextAvailable');
    expect(source).not.toContain('nativeRecordDetailsAvailable');
    expect(source).not.toContain('export type NativeRecordContextTransport');
    expect(source).not.toContain('export type NativeRecordDetailsInput');
    expect(source).not.toContain('export class NativeRecordContextError');
    expect(source).not.toContain('export class NativeRecordDetailsError');
  });
});
