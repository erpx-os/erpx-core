import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));
vi.mock('@erpx/platform-runtime-server/public/http', () => ({
  ApiError: class ApiError extends Error {
    constructor(
      readonly status: number,
      readonly code: string,
      message: string,
    ) {
      super(message);
    }
  },
}));

import { ApiError } from '@erpx/platform-runtime-server/public/http';
import {
  parseWorkEvidenceConfig,
  readNativeWorkEvidence,
  workEvidenceHttpTransport,
  type WorkEvidenceActor,
  type WorkEvidenceTransport,
} from '../../../modules/files/server/src/adapters/native-lane-22/client';
import { readNativePersonnelEvidence } from '../../../modules/files/server/src/adapters/native-lane-22/personnel-client';

type PersonnelEvidenceKind = 'evaluation-files' | 'evaluation-link' | 'employee-request-attachments';

type PersonnelEvidenceArgs = Parameters<typeof readNativePersonnelEvidence>[3];

const ENV = 'ERPX_NATIVE_FILES_CONFIG';

/** Exact development value of `ERPX_NATIVE_FILES_CONFIG`. */
const DEV_CONFIG = {
  privateBaseUrl: 'http://127.0.0.1:3198',
  timeoutMs: 10000,
  holdings: [
    {
      origin: 'https://acme.jesadakorn.com',
      host: 'acme.jesadakorn.com',
      holdingId: 'h001',
      holdingSlug: 'acme',
      companyId: 'company-1',
    },
    {
      origin: 'https://northstar.jesadakorn.com',
      host: 'northstar.jesadakorn.com',
      holdingId: 'h002',
      holdingSlug: 'northstar',
      companyId: 'company-2',
    },
    {
      origin: 'https://erpx-internal.jesadakorn.com',
      host: 'erpx-internal.jesadakorn.com',
      holdingId: 'h003',
      holdingSlug: 'erpx',
      companyId: 'company-3',
    },
  ],
};

const config = (overrides: Record<string, unknown> = {}) => structuredClone({ ...DEV_CONFIG, ...overrides });
const actor = (overrides: Record<string, unknown> = {}) =>
  ({ holdingId: 'h001', holdingSlug: 'acme', companyId: 'company-1', ...overrides }) as WorkEvidenceActor;
const hash = (value: string) => createHash('sha256').update(value).digest('hex');

const rows = [
  {
    id: 'link-1',
    set_id: 'set-1',
    purpose_key: 'medical_certificate',
    original_name: 'certificate.pdf',
    bytes: 4096,
    media_type: 'application/pdf',
    source_state: 'available',
    link_state: 'bound',
    preview_available: true,
    created_at: 1_760_000_000_000,
  },
  {
    id: 'link-2',
    set_id: 'set-2',
    purpose_key: 'medical_certificate',
    original_name: 'second.pdf',
    bytes: null,
    media_type: null,
    source_state: null,
    link_state: 'draft',
    preview_available: false,
    created_at: 1_760_000_000_001,
  },
];
const payload = { kind: 'sets', rows };
const db = {} as import('@erpx/platform-runtime-server/public/runtime/types').SqlDatabase;
const ok: WorkEvidenceTransport = async () => ({ status: 200, value: payload });

const browserRows = () => {
  const pair = {
    systemUserId: 'system:attachment-reconciliation',
    systemAssignmentId: 'system:attachment-reconciliation',
  };
  const seed = [
    { holdingId: 'h001', holdingSlug: 'simulation', host: 'simulation.erpxbrowser.test', companyId: 'acme-co' },
    { holdingId: 'h002', holdingSlug: 'riverside-lantern', host: 'riverside.erpxbrowser.test', companyId: 'riverside-co' },
    { holdingId: 'h003', holdingSlug: 'erpx', host: 'erpx.erpxbrowser.test', companyId: 'erpx-co' },
  ].map(row => ({ ...row, origin: `https://${row.host}`, ...pair }));
  const lead = seed[0]!;
  const expense = Array.from({ length: 32 }, (_, index) => ({ ...lead, companyId: `expense-co-${index + 1}` }));
  return [...seed, ...expense, { ...seed[2]!, companyId: 'browser-erpx-realm' }];
};
const browserConfig = () => ({
  privateBaseUrl: 'http://127.0.0.1:3198',
  timeoutMs: 10000,
  holdings: browserRows(),
});
const expectConfigInvalid = (value: unknown) => {
  try {
    parseWorkEvidenceConfig(value);
  } catch (error) {
    expect(error).toMatchObject({ status: 503, code: 'NATIVE_WORK_EVIDENCE_CONFIGURATION_INVALID' });
    return;
  }
  throw new Error('expected configuration to fail closed');
};

async function expect503(call: () => Promise<unknown>, code?: string) {
  try {
    await call();
    throw new Error('expected a fail-closed ApiError');
  } catch (error) {
    expect(error).toBeInstanceOf(ApiError);
    const api = error as ApiError;
    expect(api.status).toBe(503);
    if (code) expect(api.code).toBe(code);
  }
}

beforeEach(() => {
  process.env[ENV] = JSON.stringify(DEV_CONFIG);
});
afterEach(() => {
  delete process.env[ENV];
});

describe('native Files work-evidence lane 22 contract', () => {
  it('pins the exact dev config and the caller-selected Holding route', async () => {
    expect(DEV_CONFIG).toEqual({
      privateBaseUrl: 'http://127.0.0.1:3198',
      timeoutMs: 10000,
      holdings: [
        { origin: 'https://acme.jesadakorn.com', host: 'acme.jesadakorn.com', holdingId: 'h001', holdingSlug: 'acme', companyId: 'company-1' },
        { origin: 'https://northstar.jesadakorn.com', host: 'northstar.jesadakorn.com', holdingId: 'h002', holdingSlug: 'northstar', companyId: 'company-2' },
        { origin: 'https://erpx-internal.jesadakorn.com', host: 'erpx-internal.jesadakorn.com', holdingId: 'h003', holdingSlug: 'erpx', companyId: 'company-3' },
      ],
    });
    expect(
      readFileSync(
        new URL('../../../modules/files/server/src/adapters/native-lane-22/client.ts', import.meta.url),
        'utf8',
      ),
    ).not.toContain('nativeWorkEvidenceConfigured');
    expect(parseWorkEvidenceConfig(DEV_CONFIG).holdings).toHaveLength(3);

    let url: URL | undefined;
    let headers: Record<string, string> | undefined;
    const result = await readNativeWorkEvidence(actor(), db, 'leave-1', 'sets', true, async (sentUrl, sentHeaders) => {
      url = sentUrl;
      headers = sentHeaders;
      return { status: 200, value: payload };
    });
    expect(result.results).toEqual(rows);
    expect(result.success).toBe(true);
    expect(result.meta).toEqual({ changes: 0, duration: 0 });
    expect(url?.toString()).toBe('http://127.0.0.1:3198/api/v1/holdings/acme/files/work-evidence?kind=sets');
    expect(headers?.host).toBe('acme.jesadakorn.com');
    expect(headers?.origin).toBe('https://acme.jesadakorn.com');
    expect(headers?.['x-erpx-context-company']).toBe('company-1');
    expect(headers?.['x-erpx-context-record']).toBe('leave-1');
    expect(headers?.['x-erpx-files-read-only']).toBe('true');
  });

  it('selects all three registered Holdings by holdingId + holdingSlug', async () => {
    for (const [holdingId, holdingSlug, companyId, host] of [
      ['h001', 'acme', 'company-1', 'acme.jesadakorn.com'],
      ['h002', 'northstar', 'company-2', 'northstar.jesadakorn.com'],
      ['h003', 'erpx', 'company-3', 'erpx-internal.jesadakorn.com'],
    ]) {
      let url: URL | undefined;
      let headers: Record<string, string> | undefined;
      await readNativeWorkEvidence(actor({ holdingId, holdingSlug, companyId }), db, 'leave-1', 'sets', false, async (sentUrl, sentHeaders) => {
        url = sentUrl;
        headers = sentHeaders;
        return { status: 200, value: payload };
      });
      expect(url?.pathname).toBe(`/api/v1/holdings/${holdingSlug}/files/work-evidence`);
      expect(headers?.host).toBe(host);
    }
  });

  it('selects by origin but rejects a conflicting second selector', async () => {
    let url: URL | undefined;
    await readNativeWorkEvidence(actor({ holdingId: undefined, holdingSlug: undefined, origin: 'https://erpx-internal.jesadakorn.com', companyId: 'company-3' }), db, 'leave-1', 'sets', false, async (sentUrl) => {
      url = sentUrl;
      return { status: 200, value: { kind: 'sets', rows } };
    });
    expect(url?.pathname).toBe('/api/v1/holdings/erpx/files/work-evidence');

    await expect503(
      () => readNativeWorkEvidence(
        actor({ origin: 'https://northstar.jesadakorn.com' }),
        db,
        'leave-1',
        'sets',
        false,
        ok,
      ),
      'NATIVE_WORK_EVIDENCE_TARGET_UNAVAILABLE',
    );
  });

  it('never defaults to the first Holding and fails closed on unknown targets', async () => {
    const transport = vi.fn();
    for (const unknown of [
      actor({ holdingId: undefined, holdingSlug: undefined }),
      actor({ holdingId: 'h999', holdingSlug: 'unknown' }),
      actor({ holdingId: 'h001', holdingSlug: 'northstar' }),
      actor({ holdingId: undefined, holdingSlug: undefined, origin: 'https://unknown.example.com' }),
    ]) {
      await expect503(
        () => readNativeWorkEvidence(unknown, db, 'leave-1', 'sets', false, transport),
        'NATIVE_WORK_EVIDENCE_TARGET_UNAVAILABLE',
      );
    }
    expect(transport).not.toHaveBeenCalled();
  });

  it('fails closed when the actor company is not enrolled for the selected Holding', async () => {
    await expect503(
      () => readNativeWorkEvidence(actor({ companyId: 'company-2' }), db, 'leave-1', 'sets', false, ok),
      'NATIVE_WORK_EVIDENCE_COMPANY_MISMATCH',
    );
    await expect503(
      () =>
        readNativeWorkEvidence(
          actor({ holdingId: undefined, holdingSlug: undefined, origin: 'https://northstar.jesadakorn.com' }),
          db,
          'leave-1',
          'sets',
          false,
          ok,
        ),
      'NATIVE_WORK_EVIDENCE_COMPANY_MISMATCH',
    );
  });

  it('pins the rendered SQL oracle hashes with the Rust adapter', () => {
    const sets = `SELECT link.id,link.set_id,set_row.purpose_key,
             COALESCE(source.original_name,intent.original_name,'Pending file') original_name,
             COALESCE(source.bytes,intent.actual_bytes,intent.declared_bytes) bytes,
             COALESCE(source.detected_media_type,source.media_type,intent.detected_media_type,intent.media_type) media_type,
             source.source_state,link.state link_state,
             (source.preview_object_key IS NOT NULL) preview_available,
             link.created_at
           FROM attachment_sets set_row
           JOIN attachment_links link ON link.set_id=set_row.id
           LEFT JOIN attachments source
             ON source.id=link.attachment_id AND source.company_id=set_row.company_id
           LEFT JOIN upload_intents intent
             ON intent.id=link.upload_intent_id AND intent.company_id=set_row.company_id
           WHERE set_row.target_type='leave_request' AND set_row.target_id=$1
             AND set_row.company_id=$2
             AND (link.attachment_id IS NULL OR source.id IS NOT NULL)
             AND (link.upload_intent_id IS NULL OR intent.id IS NOT NULL)
             AND set_row.state IN ('draft','bound')
             AND link.state IN ('draft','bound')
             
           ORDER BY link.created_at DESC,link.id DESC`;
    const setsRo = sets
      .replace("             AND set_row.state IN ('draft','bound')\n             AND link.state IN ('draft','bound')\n             \n", "             AND set_row.state='bound'\n             AND link.state='bound'\n             AND source.source_state='available'\n");
    const legacy =
      "SELECT id,NULL::text set_id,purpose purpose_key,original_name,bytes,COALESCE(detected_media_type,media_type) media_type,source_state,'bound' link_state,(preview_object_key IS NOT NULL) preview_available,created_at FROM attachments WHERE owner_type='leave_request' AND owner_id=$1 AND company_id=$2 AND revoked_at IS NULL ORDER BY created_at DESC";
    expect(hash(sets)).toBe('ae52cad228e444d88686254b19ca7e980c19c489e5d52de8bec8ac374fa185e4');
    expect(hash(setsRo)).toBe('e376be2ebee0b6c176045f3aa67098be4fbc4137806a055ca5e7fb441daa426c');
    expect(hash(legacy)).toBe('cc8a48cf37fc9785374fd62da249df3f017675797d3901b5b6523e5608d207a4');
  });

  it('pins the result oracle hash with the Rust domain test', () => {
    expect(hash(JSON.stringify(payload))).toBe(
      'b10b0ac1f263f64aa48d591ae87edd8f1bc668ab1634dabb7699a1085ea29fce',
    );
  });

  it('rejects malformed and cross-kind responses', async () => {
    const bad: unknown[] = [
      { kind: 'legacy', rows },
      { kind: 'sets', rows: {} },
      { kind: 'sets', rows: [{ ...rows[0], set_id: null }] },
      { kind: 'sets', rows: [{ ...rows[0], preview_available: 'yes' }] },
      { kind: 'sets', rows: [{ ...rows[0], id: 7 }] },
      { rows },
    ];
    for (const value of bad)
      await expect503(
        () => readNativeWorkEvidence(actor(), db, 'leave-1', 'sets', false, async () => ({ status: 200, value })),
        'NATIVE_WORK_EVIDENCE_RESPONSE_INVALID',
      );
  });

  it('fails closed on missing config, transport failure and 4xx', async () => {
    delete process.env[ENV];
    await expect503(
      () => readNativeWorkEvidence(actor(), db, 'leave-1', 'sets', false, ok),
      'NATIVE_WORK_EVIDENCE_CONFIGURATION_REQUIRED',
    );
    process.env[ENV] = JSON.stringify(DEV_CONFIG);

    await expect503(
      () => readNativeWorkEvidence(actor(), db, 'leave-1', 'sets', false, async () => { throw new Error('offline'); }),
    );

    try {
      await readNativeWorkEvidence(actor(), db, 'leave-1', 'sets', false, async () => ({
        status: 422,
        value: { error: { code: 'WORK_EVIDENCE_READ_REQUEST_INVALID', message: 'invalid' } },
      }));
      throw new Error('expected an ApiError');
    } catch (error) {
      expect(error).toBeInstanceOf(ApiError);
      expect((error as ApiError).status).toBe(422);
      expect((error as ApiError).code).toBe('WORK_EVIDENCE_READ_REQUEST_INVALID');
    }
  });

  it('retired the TypeScript SQL: the adapter is a transport only', () => {
    const source = readFileSync(
      new URL('../../../modules/files/server/src/adapters/work-read-facts.ts', import.meta.url),
      'utf8',
    );
    expect(source).not.toMatch(/SELECT /i);
    expect(source).not.toMatch(/\.prepare\(/);
    expect(source).not.toMatch(/\.bind\(/);
    expect(source).toContain('readNativeWorkEvidence');
  });

  it('accepts the 36-row browser multi-company enrollment and selects the exact actor company', async () => {
    const multi = config({ holdings: browserRows() });
    const settings = parseWorkEvidenceConfig(multi);
    expect(settings.holdings).toHaveLength(36);
    expect(new Set(settings.holdings.map(row => `${row.holdingId}\u0000${row.companyId}`)).size).toBe(36);
    process.env[ENV] = JSON.stringify(multi);

    const seen: { url?: URL; headers?: Record<string, string> } = {};
    const capture: WorkEvidenceTransport = async (sentUrl, sentHeaders) => {
      seen.url = sentUrl;
      seen.headers = sentHeaders;
      return { status: 200, value: payload };
    };
    await readNativeWorkEvidence(
      actor({ holdingId: 'h001', holdingSlug: 'simulation', companyId: 'expense-co-32' }),
      db,
      'leave-1',
      'sets',
      false,
      capture,
    );
    expect(seen.url?.pathname).toBe('/api/v1/holdings/simulation/files/work-evidence');
    expect(seen.headers?.host).toBe('simulation.erpxbrowser.test');
    expect(seen.headers?.origin).toBe('https://simulation.erpxbrowser.test');
    expect(seen.headers?.['x-erpx-context-company']).toBe('expense-co-32');

    await readNativeWorkEvidence(
      actor({ holdingId: undefined, holdingSlug: undefined, origin: 'https://simulation.erpxbrowser.test', companyId: 'acme-co' }),
      db,
      'leave-1',
      'sets',
      false,
      capture,
    );
    expect(seen.url?.pathname).toBe('/api/v1/holdings/simulation/files/work-evidence');
    expect(seen.headers?.['x-erpx-context-company']).toBe('acme-co');

    await readNativeWorkEvidence(
      actor({ holdingId: 'h003', holdingSlug: 'erpx', companyId: 'browser-erpx-realm' }),
      db,
      'leave-1',
      'sets',
      false,
      capture,
    );
    expect(seen.url?.pathname).toBe('/api/v1/holdings/erpx/files/work-evidence');
    expect(seen.headers?.host).toBe('erpx.erpxbrowser.test');
    expect(seen.headers?.['x-erpx-context-company']).toBe('browser-erpx-realm');
  });

  it('denies unenrolled companies and selectorless actors in the multi-company enrollment without transport', async () => {
    process.env[ENV] = JSON.stringify(config({ holdings: browserRows() }));
    const transport = vi.fn(async () => ({ status: 200, value: payload }));
    for (const [selected, code] of [
      [actor({ holdingId: 'h001', holdingSlug: 'simulation', companyId: 'riverside-co' }), 'NATIVE_WORK_EVIDENCE_COMPANY_MISMATCH'],
      [
        actor({ holdingId: undefined, holdingSlug: undefined, origin: 'https://riverside.erpxbrowser.test', companyId: 'acme-co' }),
        'NATIVE_WORK_EVIDENCE_COMPANY_MISMATCH',
      ],
      [
        actor({ holdingId: undefined, holdingSlug: undefined, companyId: 'acme-co' }),
        'NATIVE_WORK_EVIDENCE_TARGET_UNAVAILABLE',
      ],
    ] as const) {
      await expect503(
        () => readNativeWorkEvidence(selected, db, 'leave-1', 'sets', false, transport),
        code,
      );
    }
    expect(transport).not.toHaveBeenCalled();
  });

  it('rejects duplicate pairs and conflicting origin, slug, host or system pairs in the enrollment', () => {
    const duplicate = browserConfig();
    duplicate.holdings.push({ ...duplicate.holdings[0]! });
    expectConfigInvalid(duplicate);

    const conflictingOrigin = browserConfig();
    conflictingOrigin.holdings[3] = {
      ...conflictingOrigin.holdings[3]!,
      origin: 'https://other.erpxbrowser.test',
      host: 'other.erpxbrowser.test',
    };
    expectConfigInvalid(conflictingOrigin);

    const conflictingSlug = browserConfig();
    conflictingSlug.holdings[3] = { ...conflictingSlug.holdings[3]!, holdingSlug: 'other' };
    expectConfigInvalid(conflictingSlug);

    const conflictingPair = browserConfig();
    conflictingPair.holdings[3] = {
      ...conflictingPair.holdings[3]!,
      systemUserId: 'other-system-user',
      systemAssignmentId: 'other-system-assignment',
    };
    expectConfigInvalid(conflictingPair);

    const partialPair = browserConfig();
    const partialRow: Record<string, unknown> = { ...partialPair.holdings[0]! };
    delete partialRow.systemAssignmentId;
    partialPair.holdings[0] = partialRow as (typeof partialPair.holdings)[number];
    expectConfigInvalid(partialPair);

    const missingPairOnSibling = browserConfig();
    const siblingRow: Record<string, unknown> = { ...missingPairOnSibling.holdings[3]! };
    delete siblingRow.systemUserId;
    delete siblingRow.systemAssignmentId;
    missingPairOnSibling.holdings[3] = siblingRow as (typeof missingPairOnSibling.holdings)[number];
    expectConfigInvalid(missingPairOnSibling);

    const missingCompany = browserConfig();
    const companyRow: Record<string, unknown> = { ...missingCompany.holdings[0]! };
    delete companyRow.companyId;
    missingCompany.holdings[0] = companyRow as (typeof missingCompany.holdings)[number];
    expectConfigInvalid(missingCompany);

    const originOwnedElsewhere = browserConfig();
    originOwnedElsewhere.holdings.push({
      ...originOwnedElsewhere.holdings[0]!,
      holdingId: 'h009',
      companyId: 'acme-co',
    });
    expectConfigInvalid(originOwnedElsewhere);
  });
});

describe('native Files personnel-evidence lane 22 contract', () => {
  const personnelPayload = (kind: PersonnelEvidenceKind) => ({
    kind,
    rows:
      kind === 'evaluation-link'
        ? [{ id: 'link-1' }]
        : kind === 'evaluation-files'
          ? [{ id: 'link-1', filename: 'file.pdf' }]
          : [
              {
                id: 'attachment-1',
                original_name: 'request.pdf',
                media_type: 'application/pdf',
                bytes: 512,
                checksum_sha256: 'abc',
                purpose: 'medical_certificate',
                revision: 2,
              },
            ],
  });
  const personnelCall = (
    kind: PersonnelEvidenceKind,
    args: PersonnelEvidenceArgs,
    overrides: Record<string, unknown> = {},
    transport?: WorkEvidenceTransport,
  ) =>
    readNativePersonnelEvidence(
      actor(overrides),
      db,
      kind,
      args,
      transport ?? (async () => ({ status: 200, value: personnelPayload(kind) })),
    );

  it('pins the three byte-identical SQL oracles with the Rust adapter', () => {
    expect(hash('SELECT l.id,a.original_name filename FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id WHERE s.company_id=$1 AND s.target_type=\'hr_evaluation_assessment\' AND s.target_id=$2 AND l.state=\'bound\' AND a.source_state=\'available\'')).toBe(
      '2fe88e15a79ddf05c007e5c602765c640ad55d034197bd2346ca994025db3c6b',
    );
    expect(hash('SELECT l.id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments f ON f.id=l.attachment_id WHERE l.id=$1 AND s.target_type=\'hr_evaluation_assessment\' AND s.target_id=$2 AND s.company_id=$3 AND l.state=\'bound\' AND f.source_state=\'available\'')).toBe(
      'b8ab97daf89b673665b79b3513782f4a98fa566932a85541d8a266e18908a08c',
    );
    expect(hash("SELECT id,original_name,media_type,bytes,checksum_sha256,purpose,revision FROM attachments WHERE owner_type='employee_request' AND owner_id=$1 AND revoked_at IS NULL ORDER BY created_at,id")).toBe(
      'd82915c70cc853729de238d6ab83be9b0424e219fac877d6684d1544ae21182a',
    );
  });

  it('routes each kind to the registered Holding with the exact scoped headers', async () => {
    for (const [kind, args, expected] of [
      ['evaluation-files', { assessmentId: 'assessment-1' }, { assessment: 'assessment-1', source: undefined, record: undefined }],
      ['evaluation-link', { assessmentId: 'assessment-1', sourceId: 'source-1' }, { assessment: 'assessment-1', source: 'source-1', record: undefined }],
      ['employee-request-attachments', { recordId: 'request-1' }, { assessment: undefined, source: undefined, record: 'request-1' }],
    ] as const) {
      let url: URL | undefined;
      let headers: Record<string, string> | undefined;
      const result = await readNativePersonnelEvidence(
        actor({ holdingId: 'h002', holdingSlug: 'northstar', companyId: 'company-2' }),
        db,
        kind,
        args,
        async (sentUrl, sentHeaders) => {
          url = sentUrl;
          headers = sentHeaders;
          return { status: 200, value: personnelPayload(kind) };
        },
      );
      expect(result.results).toEqual(personnelPayload(kind).rows);
      expect(result.meta).toEqual({ changes: 0, duration: 0 });
      expect(url?.toString()).toBe(
        `http://127.0.0.1:3198/api/v1/holdings/northstar/files/personnel-evidence?kind=${kind}`,
      );
      expect(headers?.host).toBe('northstar.jesadakorn.com');
      expect(headers?.['x-erpx-context-company']).toBe('company-2');
      expect(headers?.['x-erpx-context-assessment']).toBe(expected.assessment);
      expect(headers?.['x-erpx-context-source']).toBe(expected.source);
      expect(headers?.['x-erpx-context-record']).toBe(expected.record);
    }
  });

  it('rejects malformed rows, wrong kinds and unknown Holdings', async () => {
    await expect503(
      () => personnelCall('evaluation-files', { assessmentId: 'a-1' }, {}, async () => ({ status: 200, value: { kind: 'evaluation-files', rows: [{ id: 1, filename: 'f' }] } })),
      'NATIVE_PERSONNEL_EVIDENCE_RESPONSE_INVALID',
    );
    await expect503(
      () => personnelCall('evaluation-files', { assessmentId: 'a-1' }, {}, async () => ({ status: 200, value: { kind: 'evaluation-link', rows: [{ id: 'x' }] } })),
      'NATIVE_PERSONNEL_EVIDENCE_RESPONSE_INVALID',
    );
    await expect503(
      () => personnelCall('evaluation-files', { assessmentId: 'a-1' }, { holdingId: 'h999', holdingSlug: 'unknown' }),
      'NATIVE_WORK_EVIDENCE_TARGET_UNAVAILABLE',
    );
  });

  it('retired the personnel TS SQL: both adapters delegate to the native client', () => {
    for (const [file, api] of [
      ['people-evaluation-facts.ts', 'readNativePersonnelEvidence'],
      ['records-employee-requests-owned-facts.ts', 'readNativePersonnelEvidence'],
    ] as const) {
      const source = readFileSync(
        new URL(`../../../modules/files/server/src/adapters/${file}`, import.meta.url),
        'utf8',
      );
      expect(source).not.toMatch(/SELECT /i);
      expect(source).not.toMatch(/\.prepare\(/);
      expect(source).not.toMatch(/\.bind\(/);
      expect(source).toContain(api);
    }
    // The shared HTTP transport is exported once for both lane 22 clients.
    expect(typeof workEvidenceHttpTransport).toBe('function');
  });

  it('selects the exact enrolled company in the 36-row multi-company enrollment', async () => {
    process.env[ENV] = JSON.stringify(browserConfig());
    let headers: Record<string, string> | undefined;
    const result = await personnelCall(
      'evaluation-files',
      { assessmentId: 'assessment-1' },
      { holdingId: 'h002', holdingSlug: 'riverside-lantern', companyId: 'riverside-co' },
      async (_url, sentHeaders) => {
        headers = sentHeaders;
        return { status: 200, value: personnelPayload('evaluation-files') };
      },
    );
    expect(result.results).toEqual(personnelPayload('evaluation-files').rows);
    expect(headers?.host).toBe('riverside.erpxbrowser.test');
    expect(headers?.['x-erpx-context-company']).toBe('riverside-co');

    const transport = vi.fn(async () => ({ status: 200, value: personnelPayload('evaluation-files') }));
    await expect503(
      () =>
        personnelCall(
          'evaluation-files',
          { assessmentId: 'assessment-1' },
          { holdingId: 'h001', holdingSlug: 'simulation', companyId: 'riverside-co' },
          transport,
        ),
      'NATIVE_WORK_EVIDENCE_COMPANY_MISMATCH',
    );
    await expect503(
      () =>
        personnelCall(
          'evaluation-files',
          { assessmentId: 'assessment-1' },
          { holdingId: undefined, holdingSlug: undefined, companyId: 'acme-co' },
          transport,
        ),
      'NATIVE_WORK_EVIDENCE_TARGET_UNAVAILABLE',
    );
    expect(transport).not.toHaveBeenCalled();
  });
});

describe('native Files work-evidence lane 22 multi-company selectors and cap', () => {
  it('requires both selectors to agree in the multi-company enrollment and selects the exact company', async () => {
    process.env[ENV] = JSON.stringify(browserConfig());
    const seen: { url?: URL; headers?: Record<string, string> } = {};
    const capture: WorkEvidenceTransport = async (sentUrl, sentHeaders) => {
      seen.url = sentUrl;
      seen.headers = sentHeaders;
      return { status: 200, value: payload };
    };
    await readNativeWorkEvidence(
      actor({
        holdingId: 'h001',
        holdingSlug: 'simulation',
        origin: 'https://simulation.erpxbrowser.test',
        companyId: 'expense-co-32',
      }),
      db,
      'leave-1',
      'sets',
      false,
      capture,
    );
    expect(seen.url?.pathname).toBe('/api/v1/holdings/simulation/files/work-evidence');
    expect(seen.headers?.host).toBe('simulation.erpxbrowser.test');
    expect(seen.headers?.['x-erpx-context-company']).toBe('expense-co-32');

    const transport = vi.fn(async () => ({ status: 200, value: payload }));
    await expect503(
      () =>
        readNativeWorkEvidence(
          actor({
            holdingId: 'h002',
            holdingSlug: 'riverside-lantern',
            origin: 'https://simulation.erpxbrowser.test',
            companyId: 'riverside-co',
          }),
          db,
          'leave-1',
          'sets',
          false,
          transport,
        ),
      'NATIVE_WORK_EVIDENCE_TARGET_UNAVAILABLE',
    );
    expect(transport).not.toHaveBeenCalled();
  });

  it('preserves the 1..64 cap in the multi-company enrollment', () => {
    const full = browserConfig();
    full.holdings.push(
      ...Array.from({ length: 28 }, (_, index) => ({ ...full.holdings[0]!, companyId: `expense-co-${33 + index}` })),
    );
    expect(parseWorkEvidenceConfig(full).holdings).toHaveLength(64);

    const capped = browserConfig();
    capped.holdings.push(
      ...Array.from({ length: 29 }, (_, index) => ({ ...capped.holdings[0]!, companyId: `expense-co-${33 + index}` })),
    );
    expectConfigInvalid(capped);
  });
});

describe('native Files lane 22 missing-host derivation', () => {
  const omitHost = (row: Record<string, unknown>) => {
    const copy = { ...row };
    delete copy.host;
    return copy;
  };
  const devWithoutHost = () => DEV_CONFIG.holdings.map(row => omitHost(row));
  const browserWithoutHost = () => browserRows().map(row => omitHost(row));

  it('derives a missing work host from the validated canonical origin', async () => {
    expect(parseWorkEvidenceConfig(config({ holdings: devWithoutHost() })).holdings.map(row => row.host)).toEqual([
      'acme.jesadakorn.com',
      'northstar.jesadakorn.com',
      'erpx-internal.jesadakorn.com',
    ]);
    process.env[ENV] = JSON.stringify(config({ holdings: devWithoutHost() }));
    let headers: Record<string, string> | undefined;
    await readNativeWorkEvidence(actor(), db, 'leave-1', 'sets', false, async (_url, sentHeaders) => {
      headers = sentHeaders;
      return { status: 200, value: payload };
    });
    expect(headers?.host).toBe('acme.jesadakorn.com');
    expect(headers?.origin).toBe('https://acme.jesadakorn.com');
  });

  it('derives a missing personnel host from the validated canonical origin', async () => {
    process.env[ENV] = JSON.stringify(config({ holdings: devWithoutHost() }));
    let url: URL | undefined;
    let headers: Record<string, string> | undefined;
    const result = await readNativePersonnelEvidence(
      actor({ holdingId: 'h002', holdingSlug: 'northstar', companyId: 'company-2' }),
      db,
      'evaluation-files',
      { assessmentId: 'assessment-1' },
      async (sentUrl, sentHeaders) => {
        url = sentUrl;
        headers = sentHeaders;
        return { status: 200, value: { kind: 'evaluation-files', rows: [{ id: 'link-1', filename: 'file.pdf' }] } };
      },
    );
    expect(result.results).toEqual([{ id: 'link-1', filename: 'file.pdf' }]);
    expect(url?.pathname).toBe('/api/v1/holdings/northstar/files/personnel-evidence');
    expect(headers?.host).toBe('northstar.jesadakorn.com');
    expect(headers?.['x-erpx-context-company']).toBe('company-2');
  });

  it('enrolls explicit and derived hosts for the same Holding together', () => {
    const mixed = browserConfig();
    mixed.holdings = mixed.holdings.map((row, index) => (index % 2 ? omitHost(row) : row)) as unknown as typeof mixed.holdings;
    const settings = parseWorkEvidenceConfig(mixed);
    expect(settings.holdings).toHaveLength(36);
    expect(settings.holdings.every(row => row.host === row.origin.slice('https://'.length))).toBe(true);
    expect(parseWorkEvidenceConfig(config({ holdings: browserWithoutHost() })).holdings).toHaveLength(36);
  });

  it('rejects any present host that is null, blank, malformed or mismatched', () => {
    for (const host of [
      null,
      '',
      '   ',
      'other.jesadakorn.com',
      'acme.jesadakorn.com:8443',
      'acme.jesadakorn.com:443',
      'ACME.JESADAKORN.COM',
      'acme_jesadakorn.com',
      'acme.jesadakorn.com.',
      123,
    ]) {
      const row: Record<string, unknown> = { ...DEV_CONFIG.holdings[0] };
      row.host = host;
      expectConfigInvalid(config({ holdings: [row] }));
    }
  });

  it('derives only from a canonical https origin and rejects every other origin shape', () => {
    for (const origin of [
      null,
      '',
      'not-a-url',
      'http://acme.jesadakorn.com',
      'https://acme.jesadakorn.com/',
      'https://acme.jesadakorn.com/path',
      'https://acme.jesadakorn.com?x=1',
      'https://acme.jesadakorn.com#frag',
      'https://user@acme.jesadakorn.com',
      'https://user:pass@acme.jesadakorn.com',
      'https://acme.jesadakorn.com:8443',
      'https://acme.jesadakorn.com:443',
      'https://ACME.JESADAKORN.COM',
      'https://exa_mple.jesadakorn.com',
      'https://acme.jesadakorn.com.',
      'https://-acme.jesadakorn.com',
    ]) {
      const row: Record<string, unknown> = { ...DEV_CONFIG.holdings[0] };
      delete row.host;
      row.origin = origin;
      expectConfigInvalid(config({ holdings: [row] }));
    }
  });
});
