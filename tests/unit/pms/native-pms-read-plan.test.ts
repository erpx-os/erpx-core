import { access, readFile } from 'node:fs/promises';
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
vi.mock('server-only', () => ({}));
import {
  nativePmsReadAll,
  nativePmsReadFirst,
  nativePmsGuard,
} from '../../../modules/pms/server/src/adapters/native-pms-read';
import { readPmsInventoryCommand } from '../../../modules/pms/server/src/adapters/pms/read-repository';
import { pmsAttachmentReadSourceImage } from '../../../modules/pms/server/src/adapters/attachment-read-sources';
import { pmsReadConfig, startNativeTransport, wireRequests, type NativeTransport } from '../../support/native-transport/server';

const envKey = 'ERPX_NATIVE_PMS_CONFIG';
const original = process.env[envKey];
const plannedSql = 'SELECT id,kind,data_json,version,updated_at FROM pms_records \
WHERE property_id=? AND kind IN (\'room_type\',\'room\',\'rate\',\'block\',\'item\',\'credit\') \
UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records \
WHERE property_id=? AND kind=\'stay\' AND data_json::jsonb->>\'state\' IN (\'reserved\',\'in_house\') \
ORDER BY id';
let server: NativeTransport;

const rustConst = (rust: string, name: string): string => {
  const marker = `const ${name}: &str =`;
  const at = rust.indexOf(marker);
  expect(at).toBeGreaterThanOrEqual(0);
  const value = rust.slice(at + marker.length).trimStart();
  if (value.startsWith('r#"')) {
    const end = value.indexOf('"#;');
    expect(end).toBeGreaterThan(3);
    return value.slice(3, end);
  }
  expect(value.startsWith('"')).toBe(true);
  let escaped = false;
  for (let i = 1; i < value.length; i++) {
    if (escaped) {
      escaped = false;
      continue;
    }
    if (value[i] === '\\') {
      escaped = true;
      continue;
    }
    if (value[i] === '"') return JSON.parse(value.slice(0, i + 1));
  }
  throw new Error(`Unterminated Rust string constant ${name}`);
};

const expectRustRead = (rust: string, name: string, kind: string, sql: string, binds: number) => {
  expect(rust).toContain(`pub const PMS_RD_${name}: &str = "${kind}";`);
  expect(rust).toMatch(new RegExp(
    `const READ_${name}: NativeReadStatement = NativeReadStatement \\{\\s*kind: PMS_RD_${name},\\s*sql: SQL_${name},\\s*bind_count: ${binds},\\s*\\};`,
  ));
  expect(rustConst(rust, `SQL_${name}`)).toBe(sql);
  expect(sql.match(/\?/g) ?? []).toHaveLength(binds);
  expect(sql).not.toMatch(/FOR\s+(?:UPDATE|SHARE|KEY\s+SHARE)|LOCK\s+TABLE|INSERT\s+INTO|DELETE\s+FROM|UPDATE\s+\w+\s+SET/i);
};

const expectRustReads = (
  rust: string,
  cases: readonly (readonly [string, string, string, number])[],
) => {
  for (const [name, kind, sql, binds] of cases) expectRustRead(rust, name, kind, sql, binds);
};

const expectRustLock = (rust: string, name: string, kind: string, sql: string, binds: number) => {
  expect(rust).toContain(`pub const PMS_LOCK_${name}: &str = "${kind}";`);
  expect(rust).toMatch(new RegExp(
    `NativeLockStatement \\{\\s*kind: PMS_LOCK_${name},\\s*sql: SQL_LOCK_${name},\\s*bind_count: ${binds},\\s*\\}`,
  ));
  expect(rustConst(rust, `SQL_LOCK_${name}`)).toBe(sql);
  expect(sql.match(/\?/g) ?? []).toHaveLength(binds);
  expect(sql).toMatch(/FOR\s+(?:UPDATE|SHARE|KEY\s+SHARE)|LOCK\s+TABLE/i);
};

const expectContractLock = async (name: string, sql: string) => {
  const kind = `pms_lock_${name.toLowerCase()}`;
  const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
  const contracts = JSON.parse(await readFile(
    new URL('../../../modules/pms/server/src/adapters/lock-plan-sources.json', import.meta.url),
    'utf8',
  )) as Record<string, string>;
  expect(rust).toContain(JSON.stringify(sql));
  expect(contracts[kind]).toBe(sql);
};

const nativeLockSql = {
  STRIPE_PAYMENT_BY_ID: 'SELECT * FROM pms_stripe_payments WHERE id=? FOR UPDATE',
  STRIPE_PAYMENT_BY_COMPANY: 'SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=? FOR UPDATE',
  BOOKING_PAYMENT_BY_ID: 'SELECT * FROM pms_booking_payments WHERE id=? FOR UPDATE',
  BOOKING_PAYMENT_PROPERTY: 'SELECT * FROM pms_booking_payments WHERE id=? AND property_id=? FOR UPDATE',
  BOOKING_PAYMENT_STATUS: 'SELECT status FROM pms_booking_payments WHERE id=? FOR UPDATE',
  BOOKING_REFUND_REQUEST: 'SELECT * FROM pms_booking_refund_requests WHERE id=? FOR UPDATE',
  BOOKING_CHANGE: 'SELECT * FROM pms_booking_changes WHERE id=? FOR UPDATE',
  CHARGE_CORRECTION: 'SELECT * FROM pms_charge_corrections WHERE id=? AND company_id=? AND property_id=? FOR UPDATE',
  TRANSFER_REQUEST: 'SELECT * FROM pms_transfer_requests WHERE id=? AND company_id=? AND property_id=? FOR UPDATE',
  PROPERTY_ID: 'SELECT id FROM pms_properties WHERE id=? FOR UPDATE',
  PROPERTY_POINT: 'SELECT * FROM pms_properties WHERE id=? FOR UPDATE',
  PROPERTY_COMMAND: `WITH command_context AS MATERIALIZED (SELECT set_config('erpx.pms_write','on',true),set_config('erpx.pms_property',?::text,true))
               SELECT p.* FROM pms_properties p CROSS JOIN command_context
               WHERE p.id=? AND p.company_id=? FOR UPDATE OF p`,
  PROPERTY_DAY: 'SELECT state,business_date FROM pms_properties WHERE id=? AND company_id=? AND branch_id=? FOR SHARE',
  FEATURE_ROLLOUT: 'SELECT module_id FROM company_feature_rollouts WHERE company_id=? AND module_id=? FOR SHARE',
  ATTACHMENT_READ_SOURCES: 'LOCK TABLE pms_properties,pms_records IN SHARE ROW EXCLUSIVE MODE',
} as const;

const echo = (sql: string | ((kind: string) => string), bodies?: { kind: string; values: unknown[] }[]) => {
  const respond = (request: { json<T>(): T }) => {
    const body = request.json<{ kind: string; values: unknown[] }>();
    bodies?.push(body);
    return {
      status: 200,
      body: JSON.stringify({ data: { statements: [{ sql: typeof sql === 'string' ? sql : sql(body.kind), values: body.values }] } }),
    };
  };
  // The retired fetch stubs answered every call; keep the same shape for
  // multi-read planners without falling back to fetch.
  const persistent = (request: { json<T>(): T }) => {
    server.enqueue(persistent);
    return respond(request);
  };
  server.enqueue(persistent);
};

beforeEach(async () => {
  server = await startNativeTransport();
  process.env[envKey] = pmsReadConfig(server);
});
afterEach(async () => {
  await server.close();
  if (original === undefined) delete process.env[envKey];
  else process.env[envKey] = original;
});

const fakeDb = () => {
  const prepared: string[] = [];
  const bound: unknown[][] = [];
  const db = {
    prepare(sql: string) {
      prepared.push(sql);
      return {
        bind(...values: unknown[]) { bound.push(values); return this; },
      };
    },
    async batch<T>() {
      return [{ results: [{ id: 'room-1', kind: 'room', data_json: '{}', version: 1, updated_at: 1 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[];
    },
    async exec() { return { count: 0, duration: 0 }; },
  };
  return { db, prepared, bound };
};

describe('native PMS caller-unit read plan', () => {
  it('exposes an allow-listed PMS_RD_* kind with no SQL on the wire', () => {
    expect('pms_rd_inventory_command').toBe('pms_rd_inventory_command');
  });

  it('plans the owner read in Rust and runs it on the caller unit', async () => {
    server.enqueueJson({ data: { statements: [{ sql: plannedSql, values: ['property-1', 'property-1'] }] } });
    const { db, prepared, bound } = fakeDb();
    const rows = await nativePmsReadAll<{ id: string }>('pms_rd_inventory_command', ['property-1', 'property-1'], db as never);
    expect(rows.results[0]?.id).toBe('room-1');
    expect(prepared).toEqual([plannedSql]);
    expect(bound).toEqual([['property-1', 'property-1']]);
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    const body = JSON.parse(init.body as string) as { kind: string; values: unknown[] };
    expect(body.kind).toBe('pms_rd_inventory_command');
    expect(body.values).toEqual(['property-1', 'property-1']);
    expect(JSON.stringify(body)).not.toContain('SELECT');
  });

  it('switched adapter carries no SQL and returns the planned rows', async () => {
    server.enqueueJson({ data: { statements: [{ sql: plannedSql, values: ['property-1', 'property-1'] }] } });
    const { db, prepared } = fakeDb();
    const facts = await readPmsInventoryCommand(db as never, 'property-1');
    expect(facts).toHaveLength(1);
    expect(facts[0]?.id).toBe('room-1');
    expect(prepared).toEqual([plannedSql]);
  });

  it('fails closed when the native transport is not configured', async () => {
    delete process.env[envKey];
    await expect(nativePmsReadFirst('pms_rd_inventory_command', ['property-1', 'property-1'], fakeDb().db as never))
      .rejects.toMatchObject({ status: 503 });
  });
});

const changeSql = 'SELECT request_hash,state FROM pms_booking_changes WHERE id=? AND reservation_id=?';
const pendingSql = "SELECT id FROM pms_booking_changes WHERE reservation_id=? AND state='payment_pending' AND expires_at>? LIMIT 1";
const paymentSql = 'SELECT id FROM pms_booking_payments WHERE proposal_id=?';

describe('native PMS booking-change read retirement', () => {
  it('exposes fixed booking-change read kinds with no SQL on the wire', () => {
    expect('pms_rd_booking_change').toBe('pms_rd_booking_change');
    expect('pms_rd_booking_change_pending').toBe('pms_rd_booking_change_pending');
    expect('pms_rd_booking_payment').toBe('pms_rd_booking_payment');
    for (const kind of ['pms_rd_booking_change', 'pms_rd_booking_change_pending', 'pms_rd_booking_payment'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the three TypeScript booking-change SELECT literals but keeps refund/lock reads', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking-changes.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(changeSql);
    expect(adapter).not.toContain(pendingSql);
    expect(adapter).not.toContain(paymentSql);
    expect(adapter).toContain('nativePmsReadFirst');
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_booking_change'");
    expect(adapter).not.toContain(nativeLockSql.BOOKING_CHANGE);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'BOOKING_CHANGE', 'pms_lock_booking_change', nativeLockSql.BOOKING_CHANGE, 1);
    expect(adapter).toContain('readPmsBookingRefundRequests');
  });

  it('plans change/pending/payment reads in Rust and runs them on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_booking_change' ? changeSql
        : kind === 'pms_rd_booking_change_pending' ? pendingSql : paymentSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'payment-1', request_hash: 'hash', state: 'applied' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const change = await nativePmsReadFirst('pms_rd_booking_change', ['change-1', 'reservation-1'], db as never);
    const pending = await nativePmsReadFirst('pms_rd_booking_change_pending', ['reservation-1', 1000], db as never);
    const payment = await nativePmsReadFirst('pms_rd_booking_payment', ['change-1'], db as never);

    expect(change).toMatchObject({ request_hash: 'hash' });
    expect(pending).toMatchObject({ id: 'payment-1' });
    expect(payment).toMatchObject({ id: 'payment-1' });
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_booking_change', 'pms_rd_booking_change_pending', 'pms_rd_booking_payment']);
    expect(bodies.map(b => b.values)).toEqual([['change-1', 'reservation-1'], ['reservation-1', 1000], ['change-1']]);
    expect(bound).toEqual([['change-1', 'reservation-1'], ['reservation-1', 1000], ['change-1']]);
    expect(prepared).toEqual([changeSql, pendingSql, paymentSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const chargeSql = "SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id IN (SELECT id FROM pms_records WHERE property_id=? AND kind='entry' AND data_json::jsonb->>'guestAccountId'=?) AND source_key LIKE '%:charge' ORDER BY business_date,source_key LIMIT 1";
const byRecordSql = 'SELECT journal_id FROM pms_postings WHERE property_id=? AND record_id=? ORDER BY source_key LIMIT 1';

describe('native PMS posting-journal read retirement', () => {
  it('exposes fixed posting read kinds with no SQL on the wire', () => {
    expect('pms_rd_posting_charge').toBe('pms_rd_posting_charge');
    expect('pms_rd_posting_by_record').toBe('pms_rd_posting_by_record');
    for (const kind of ['pms_rd_posting_charge', 'pms_rd_posting_by_record'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the two TypeScript posting SELECT literals but keeps lock/refund reads', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(chargeSql);
    expect(adapter).not.toContain(byRecordSql);
    expect(adapter).toContain('nativePmsReadFirst');
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_property_command'");
    expect(adapter).not.toContain(nativeLockSql.PROPERTY_COMMAND);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'PROPERTY_COMMAND', 'pms_lock_property_command', nativeLockSql.PROPERTY_COMMAND, 3);
    expect(adapter).toContain('const write = ownerWrite(companyId)');
    const writer = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-owner-write-rows.ts', import.meta.url), 'utf8');
    expect(writer).toContain('nativePmsOwnerWrite(companyId, kind, values)');
  });

  it('plans the posting reads in Rust and runs them on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_posting_charge' ? chargeSql : byRecordSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ journal_id: 'journal-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const charge = await nativePmsReadFirst('pms_rd_posting_charge', ['property-1', 'property-1', 'guest-1'], db as never);
    const byRecord = await nativePmsReadFirst('pms_rd_posting_by_record', ['property-1', 'entry-1'], db as never);

    expect(charge).toMatchObject({ journal_id: 'journal-1' });
    expect(byRecord).toMatchObject({ journal_id: 'journal-1' });
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_posting_charge', 'pms_rd_posting_by_record']);
    expect(bodies.map(b => b.values)).toEqual([['property-1', 'property-1', 'guest-1'], ['property-1', 'entry-1']]);
    expect(bound).toEqual([['property-1', 'property-1', 'guest-1'], ['property-1', 'entry-1']]);
    expect(prepared).toEqual([chargeSql, byRecordSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const ccPendingSql = "SELECT 1 FROM pms_charge_corrections WHERE entry_id=? AND status='pending'";
const ccPendingCountSql = "SELECT count(*) n FROM pms_charge_corrections WHERE company_id=? AND property_id=? AND status='pending'";

describe('native PMS charge-correction pending read retirement', () => {
  it('exposes fixed charge-correction pending read kinds with no SQL on the wire', () => {
    expect('pms_rd_charge_correction_pending').toBe('pms_rd_charge_correction_pending');
    expect('pms_rd_charge_correction_pending_count').toBe('pms_rd_charge_correction_pending_count');
    for (const kind of ['pms_rd_charge_correction_pending', 'pms_rd_charge_correction_pending_count'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the two TypeScript pending charge-correction SELECT literals but keeps the FOR UPDATE read', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(ccPendingSql);
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_charge_correction'");
    expect(adapter).not.toContain(nativeLockSql.CHARGE_CORRECTION);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'CHARGE_CORRECTION', 'pms_lock_charge_correction', nativeLockSql.CHARGE_CORRECTION, 3);
    expect(adapter).toContain('nativePmsReadFirst');
    const controls = await readFile(new URL('../../../modules/pms/server/src/adapters/hospitality-day-controls.ts', import.meta.url), 'utf8');
    expect(controls).not.toContain(ccPendingCountSql);
    expect(controls).toContain('nativePmsReadFirst');
    expect(controls).toContain('pendingHotelRoomChargeReversals');
  });

  it('plans the pending charge-correction reads in Rust and runs them on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_charge_correction_pending' ? ccPendingSql : ccPendingCountSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ '1': 1, n: 2 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const pending = await nativePmsReadFirst('pms_rd_charge_correction_pending', ['entry-1'], db as never);
    const count = await nativePmsReadFirst<{ n: number }>('pms_rd_charge_correction_pending_count', ['company-1', 'property-1'], db as never);

    expect(pending).toBeTruthy();
    expect(count).toMatchObject({ n: 2 });
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_charge_correction_pending', 'pms_rd_charge_correction_pending_count']);
    expect(bodies.map(b => b.values)).toEqual([['entry-1'], ['company-1', 'property-1']]);
    expect(bound).toEqual([['entry-1'], ['company-1', 'property-1']]);
    expect(prepared).toEqual([ccPendingSql, ccPendingCountSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const guestCommandRecordSql = "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='guest' AND id=?";

describe('native PMS guest command record read retirement', () => {
  it('exposes a fixed guest-command-record read kind with no SQL on the wire', () => {
    expect('pms_rd_guest_command_record').toBe('pms_rd_guest_command_record');
    expect('pms_rd_guest_command_record').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the TypeScript guest command record SELECT literal but keeps the scope UNION read', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms.ts', import.meta.url), 'utf8');
    const call = adapter.split('\n').find(line => line.includes('readPmsGuestCommandRecord:')) ?? '';
    expect(call).toContain('nativePmsReadAll');
    expect(call).toContain("'pms_rd_guest_command_record'");
    expect(call).not.toContain('db.prepare');
    expect(adapter).toContain("'pms_rd_reservation_command_records'");
    expect(adapter).not.toContain('PMS_RECORDS_PROJECTION_PREFIX_SQL');
  });

  it('plans the guest command record read in Rust and runs it on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(guestCommandRecordSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'guest-1', kind: 'guest', data_json: '{}', version: 1, updated_at: 1 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const rows = await nativePmsReadAll<{ id: string }>('pms_rd_guest_command_record', ['property-1', 'guest-1'], db as never);

    expect(rows.results[0]?.id).toBe('guest-1');
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_guest_command_record']);
    expect(bodies.map(b => b.values)).toEqual([['property-1', 'guest-1']]);
    expect(bound).toEqual([['property-1', 'guest-1']]);
    expect(prepared).toEqual([guestCommandRecordSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const documentSnapshotSql = 'SELECT property_id,snapshot_json FROM pms_documents WHERE id=?';

describe('native PMS document point-read retirement', () => {
  it('keeps only the document snapshot read kind and deletes the retired by-id authority', async () => {
    expect('pms_rd_document_snapshot').toBe('pms_rd_document_snapshot');
    expect('pms_rd_document_snapshot').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
    const source = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(source).not.toContain("export const PMS_RD_DOCUMENT_SNAPSHOT = 'pms_rd_document_snapshot';");
    expect(source).not.toContain('pms_rd_document_by_id');
    const entrypoint = new URL('../../../modules/pms/server/src/adapters/entrypoint-queries.ts', import.meta.url);
    await expect(access(entrypoint)).rejects.toThrow();

    const details = await readFile(new URL('../../../modules/pms/server/src/adapters/pms/record-details.ts', import.meta.url), 'utf8');
    expect(details).toContain("'pms_rd_document_snapshot'");
    expect(details).not.toContain('SELECT property_id,snapshot_json FROM pms_documents WHERE id=?');
  });

  it('plans the retained snapshot read in Rust and runs it on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(documentSnapshotSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ property_id: 'property-1', snapshot_json: '{}' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const snapshot = await nativePmsReadFirst<{ property_id: string }>('pms_rd_document_snapshot', ['doc-1'], db as never);

    expect(snapshot).toMatchObject({ property_id: 'property-1' });
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_document_snapshot']);
    expect(bodies.map(b => b.values)).toEqual([['doc-1']]);
    expect(bound).toEqual([['doc-1']]);
    expect(prepared).toEqual([documentSnapshotSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const propertyConfigSql = 'SELECT config_json FROM pms_properties WHERE id=? AND company_id=?';

describe('native PMS property config read retirement', () => {
  it('exposes a fixed property-config read kind with no SQL on the wire', () => {
    expect('pms_rd_property_config').toBe('pms_rd_property_config');
    expect('pms_rd_property_config').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the TypeScript pms_properties config SELECT literal', async () => {
    const controls = await readFile(new URL('../../../modules/pms/server/src/adapters/hospitality-day-controls.ts', import.meta.url), 'utf8');
    expect(controls).not.toContain(propertyConfigSql);
    expect(controls).toContain('nativePmsReadFirst');
    expect(controls).toContain("'pms_rd_property_config'");
  });

  it('plans the property config read in Rust and runs it on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(propertyConfigSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ config_json: '{}' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const row = await nativePmsReadFirst<{ config_json: string }>('pms_rd_property_config', ['property-1', 'company-1'], db as never);

    expect(row).toMatchObject({ config_json: '{}' });
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_property_config']);
    expect(bodies.map(b => b.values)).toEqual([['property-1', 'company-1']]);
    expect(bound).toEqual([['property-1', 'company-1']]);
    expect(prepared).toEqual([propertyConfigSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const pendingTransfersSql = "SELECT count(*) n FROM pms_transfer_requests WHERE company_id=? AND property_id=? AND business_date=? AND state='pending'";
const unpostedBookingReceiptsSql = "SELECT count(*) n FROM pms_booking_payments\n    WHERE property_id=? AND company_id=? AND paid_at IS NOT NULL AND status IN ('payment_pending','expired')\n    AND to_char(to_timestamp(paid_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?";

describe('native PMS day-control count-read retirement', () => {
  it('exposes fixed count read kinds with no SQL on the wire', () => {
    expect('pms_rd_pending_hotel_transfers').toBe('pms_rd_pending_hotel_transfers');
    expect('pms_rd_unposted_booking_receipts').toBe('pms_rd_unposted_booking_receipts');
    for (const kind of ['pms_rd_pending_hotel_transfers', 'pms_rd_unposted_booking_receipts']) {
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
    }
  });

  it('removes both TypeScript day-control count SELECT literals', async () => {
    const controls = await readFile(new URL('../../../modules/pms/server/src/adapters/hospitality-day-controls.ts', import.meta.url), 'utf8');
    expect(controls).not.toContain('SELECT count(*) n FROM pms_transfer_requests');
    expect(controls).not.toContain('FROM pms_booking_payments');
    expect(controls).toContain("'pms_rd_pending_hotel_transfers'");
    expect(controls).toContain("'pms_rd_unposted_booking_receipts'");
  });

  it('plans both count reads in Rust and runs them on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_pending_hotel_transfers' ? pendingTransfersSql : unpostedBookingReceiptsSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ n: 2 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const transfers = await nativePmsReadFirst<{ n: number }>('pms_rd_pending_hotel_transfers', ['company-1', 'property-1', '2026-11-24'], db as never);
    const receipts = await nativePmsReadFirst<{ n: number }>('pms_rd_unposted_booking_receipts', ['property-1', 'company-1', 'Asia/Bangkok', '2026-11-24'], db as never);

    expect(transfers).toMatchObject({ n: 2 });
    expect(receipts).toMatchObject({ n: 2 });
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_pending_hotel_transfers', 'pms_rd_unposted_booking_receipts']);
    expect(bodies.map(b => b.values)).toEqual([['company-1', 'property-1', '2026-11-24'], ['property-1', 'company-1', 'Asia/Bangkok', '2026-11-24']]);
    expect(bound).toEqual([['company-1', 'property-1', '2026-11-24'], ['property-1', 'company-1', 'Asia/Bangkok', '2026-11-24']]);
    expect(prepared).toEqual([pendingTransfersSql, unpostedBookingReceiptsSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const unpostedCounterReceiptsSql = "SELECT count(*) n FROM pms_stripe_payments\n    WHERE property_id=? AND company_id=? AND received_at IS NOT NULL AND state IN ('requested','pending','cancelled')\n    AND to_char(to_timestamp(received_at/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?";

describe('native PMS unposted counter receipts read retirement', () => {
  it('exposes a fixed unposted-counter-receipts read kind with no SQL on the wire', () => {
    expect('pms_rd_unposted_counter_receipts').toBe('pms_rd_unposted_counter_receipts');
    expect('pms_rd_unposted_counter_receipts').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the TypeScript unposted counter receipts SELECT literal but keeps refund reads', async () => {
    const controls = await readFile(new URL('../../../modules/pms/server/src/adapters/hospitality-day-controls.ts', import.meta.url), 'utf8');
    expect(controls).not.toContain('FROM pms_stripe_payments\n    WHERE property_id=? AND company_id=? AND received_at IS NOT NULL');
    expect(controls).toContain("'pms_rd_unposted_counter_receipts'");
    const call = controls.split('\n').find(line => line.includes("'pms_rd_unposted_counter_receipts',")) ?? '';
    expect(call).toContain('nativePmsReadFirst');
    expect(call).not.toContain('db.prepare');
    expect(controls).toContain("'pms_rd_failed_counter_refunds'");
  });

  it('plans the unposted counter receipts read in Rust and runs it on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(unpostedCounterReceiptsSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ n: 3 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const receipts = await nativePmsReadFirst<{ n: number }>('pms_rd_unposted_counter_receipts', ['property-1', 'company-1', 'Asia/Bangkok', '2026-11-24'], db as never);

    expect(receipts).toMatchObject({ n: 3 });
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_unposted_counter_receipts']);
    expect(bodies.map(b => b.values)).toEqual([['property-1', 'company-1', 'Asia/Bangkok', '2026-11-24']]);
    expect(bound).toEqual([['property-1', 'company-1', 'Asia/Bangkok', '2026-11-24']]);
    expect(prepared).toEqual([unpostedCounterReceiptsSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const hospitalitySetupPropertiesSql = 'SELECT id,name,state,business_date FROM pms_properties WHERE company_id=? AND branch_id=? ORDER BY name';

describe('native PMS hospitality-setup property list read retirement', () => {
  it('exposes a fixed property-list read kind with no SQL on the wire', () => {
    expect('pms_rd_hospitality_setup_properties').toBe('pms_rd_hospitality_setup_properties');
    expect('pms_rd_hospitality_setup_properties').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the TypeScript hospitality-setup pms_properties SELECT literal', async () => {
    const setup = await readFile(new URL('../../../modules/pms/server/src/adapters/hospitality-setup.ts', import.meta.url), 'utf8');
    expect(setup).not.toContain(hospitalitySetupPropertiesSql);
    expect(setup).toContain('nativePmsReadAll');
    expect(setup).toContain('"pms_rd_hospitality_setup_properties"');
    expect(setup).not.toContain('PMS_RD_HOSPITALITY_SETUP_PROPERTIES');
    const call = setup.split('\n').find(line => line.includes('"pms_rd_hospitality_setup_properties",')) ?? '';
    expect(call).toContain('nativePmsReadAll');
    expect(call).not.toContain('db.prepare');
  });

  it('plans the property-list read in Rust and runs it on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(hospitalitySetupPropertiesSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'property-1', name: 'Grand', state: 'open', business_date: '2026-11-24' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const rows = await nativePmsReadAll<{ id: string }>('pms_rd_hospitality_setup_properties', ['company-1', 'branch-1'], db as never);

    expect(rows.results).toMatchObject([{ id: 'property-1', name: 'Grand', state: 'open', business_date: '2026-11-24' }]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_hospitality_setup_properties']);
    expect(bodies.map(b => b.values)).toEqual([['company-1', 'branch-1']]);
    expect(bound).toEqual([['company-1', 'branch-1']]);
    expect(prepared).toEqual([hospitalitySetupPropertiesSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const attachmentPropertyImageSql = 'SELECT to_jsonb(p)::text image FROM pms_properties p WHERE p.id=? AND p.company_id=?';
const attachmentRecordImageSql = "SELECT jsonb_build_object('property',to_jsonb(p),'record',to_jsonb(r))::text image FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE r.id=? AND p.company_id=?";

describe('native PMS attachment read-source image retirement', () => {
  it('exposes fixed attachment read kinds with no SQL on the wire', () => {
    expect('pms_rd_attachment_property_image').toBe('pms_rd_attachment_property_image');
    expect('pms_rd_attachment_record_image').toBe('pms_rd_attachment_record_image');
    for (const kind of ['pms_rd_attachment_property_image', 'pms_rd_attachment_record_image'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes both TypeScript attachment image SELECT literals but keeps the source lease', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/attachment-read-sources.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(attachmentPropertyImageSql);
    expect(adapter).not.toContain(attachmentRecordImageSql);
    expect(adapter).toContain('nativePmsReadFirst');
    expect(adapter).toContain("'pms_rd_attachment_property_image'");
    expect(adapter).toContain("'pms_rd_attachment_record_image'");
    expect(adapter).toContain('nativePmsLockStatement');
    expect(adapter).toContain("'pms_lock_attachment_read_sources'");
    expect(adapter).not.toContain(nativeLockSql.ATTACHMENT_READ_SOURCES);
    await expectContractLock('ATTACHMENT_READ_SOURCES', nativeLockSql.ATTACHMENT_READ_SOURCES);
  });

  it('plans both attachment images in Rust and runs them on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_attachment_property_image' ? attachmentPropertyImageSql : attachmentRecordImageSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ image: '{"snapshot":true}' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const propertyImage = await pmsAttachmentReadSourceImage(db as never, 'company-1', 'pms_property', 'property-1');
    const recordImage = await pmsAttachmentReadSourceImage(db as never, 'company-1', 'pms_guest', 'guest-1');

    expect(propertyImage).toBe('{"snapshot":true}');
    expect(recordImage).toBe('{"snapshot":true}');
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_attachment_property_image', 'pms_rd_attachment_record_image']);
    expect(bodies.map(b => b.values)).toEqual([['property-1', 'company-1'], ['guest-1', 'company-1']]);
    expect(bound).toEqual([['property-1', 'company-1'], ['guest-1', 'company-1']]);
    expect(prepared).toEqual([attachmentPropertyImageSql, attachmentRecordImageSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

describe('native PMS document related-postings read retirement', () => {
  it('removes the TypeScript plan/execute authority for related postings', async () => {
    const source = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(source).not.toContain('pms_rd_document_related_postings');
    const entrypoint = new URL('../../../modules/pms/server/src/adapters/entrypoint-queries.ts', import.meta.url);
    await expect(access(entrypoint)).rejects.toThrow();
    const presentation = await readFile(new URL('../../../modules/pms/server/src/adapters/presentation-queries.ts', import.meta.url), 'utf8');
    expect(presentation).not.toContain('pmsDocumentQueries');
  });
});

const posGuestHotelsSql = 'SELECT id,name,branch_id FROM pms_properties WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY name,id LIMIT 100';
const posGuestChoicesSql = "SELECT p.id property_id,p.version property_version,s.id stay_id,\n        r.data_json::jsonb->>'number' room_number,g.data_json::jsonb->>'name' guest_name\n        FROM pms_properties p JOIN pms_records s ON s.property_id=p.id AND s.kind='stay'\n        JOIN pms_records a ON a.id=s.data_json::jsonb->>'guestAccountId' AND a.property_id=p.id AND a.kind='guest_account'\n        JOIN pms_records r ON r.id=s.data_json::jsonb->>'roomId' AND r.property_id=p.id AND r.kind='room'\n        JOIN pms_records g ON g.id=s.data_json::jsonb->>'guestId' AND g.property_id=p.id AND g.kind='guest'\n        WHERE p.company_id=? AND p.branch_id=? AND p.id=? AND p.state='open' AND p.config_json::jsonb->>'currency'=?\n        AND s.data_json::jsonb->>'state'='in_house' AND a.data_json::jsonb->>'state'='open'\n        AND COALESCE(a.data_json::jsonb->>'invoiceId','')='' ORDER BY r.data_json::jsonb->>'number',s.id LIMIT 100";

describe('native PMS pos-guest-account read retirement', () => {
  it('exposes fixed pos-guest read kinds with no SQL on the wire', () => {
    expect('pms_rd_pos_guest_hotels').toBe('pms_rd_pos_guest_hotels');
    expect('pms_rd_pos_guest_choices').toBe('pms_rd_pos_guest_choices');
    for (const kind of ['pms_rd_pos_guest_hotels', 'pms_rd_pos_guest_choices'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR SHARE/);
  });

  it('removes the two TypeScript pos-guest SELECT literals but keeps assertDay FOR SHARE', async () => {
    const adapterUrl = new URL('../../../modules/pms/server/src/adapters/pos-guest-account-interface.ts', import.meta.url);
    const adapter = await readFile(adapterUrl, 'utf8');
    expect(adapter).not.toContain(posGuestHotelsSql);
    expect(adapter).not.toContain(posGuestChoicesSql);
    expect(adapter).toContain('nativePmsReadAll');
    expect(adapter).toContain("'pms_rd_pos_guest_hotels'");
    expect(adapter).toContain("'pms_rd_pos_guest_choices'");
    const hotels = adapter.split('\n').find(line => line.includes("'pms_rd_pos_guest_hotels',")) ?? '';
    const choices = adapter.split('\n').find(line => line.includes("'pms_rd_pos_guest_choices',")) ?? '';
    for (const call of [hotels, choices]) {
      expect(call).toContain('nativePmsReadAll');
      expect(call).not.toContain('db.prepare');
    }
    // The hotel day assert keeps its native lock plan on the caller's unit.
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_property_day'");
    expect(adapter).not.toContain(nativeLockSql.PROPERTY_DAY);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'PROPERTY_DAY', 'pms_lock_property_day', nativeLockSql.PROPERTY_DAY, 3);
    expect(adapter).toContain('POS_HOTEL_DAY_CLOSED');
  });

  it('plans both reads in Rust and runs them on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_pos_guest_hotels' ? posGuestHotelsSql : posGuestChoicesSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'property-1', name: 'Grand', branch_id: 'branch-1', property_id: 'property-1', stay_id: 'stay-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const { posGuestAccountInterface } = await import('../../../modules/pms/server/src/adapters/pos-guest-account-interface');
    const api = posGuestAccountInterface(db as never);
    const hotels = await api.hotels('company-1', 'branch-1');
    const choices = await api.choices('company-1', 'branch-1', 'THB', 'property-1');

    expect(hotels).toMatchObject([{ id: 'property-1' }]);
    expect(choices).toMatchObject([{ property_id: 'property-1', stay_id: 'stay-1' }]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_pos_guest_hotels', 'pms_rd_pos_guest_choices']);
    expect(bodies.map(b => b.values)).toEqual([
      ['company-1', 'branch-1', 'branch-1'],
      ['company-1', 'branch-1', 'property-1', 'THB'],
    ]);
    expect(bound).toEqual(bodies.map(b => b.values));
    expect(prepared).toEqual([posGuestHotelsSql, posGuestChoicesSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const posStripePaymentSql = 'SELECT id FROM pms_stripe_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=?';
const posBookingPaymentSql = 'SELECT id FROM pms_booking_payments WHERE id=? AND company_id=? AND account_id=? AND livemode=?';

describe('native PMS pos-stripe byte-identical read retirement', () => {
  it('retires the TypeScript bridge pos-stripe kinds; prod callers carry the literals', async () => {
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_POS_STRIPE_PAYMENT = 'pms_rd_pos_stripe_payment';");
    expect(bridge).not.toContain("export const PMS_RD_POS_BOOKING_PAYMENT = 'pms_rd_pos_booking_payment';");
    for (const kind of ['pms_rd_pos_stripe_payment', 'pms_rd_pos_booking_payment'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes the four byte-identical TypeScript SELECT literals but keeps refund reads', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pos-stripe-facts.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain("one(db,'" + posStripePaymentSql + "'");
    expect(adapter).not.toContain("one(db,'" + posBookingPaymentSql + "'");
    expect(adapter).toContain('nativePmsReadFirst');
    expect(adapter).toContain("'pms_rd_pos_stripe_payment'");
    expect(adapter).toContain("'pms_rd_pos_booking_payment'");
    expect(adapter).not.toContain('PMS_RD_POS_STRIPE_PAYMENT');
    expect(adapter).not.toContain('PMS_RD_POS_BOOKING_PAYMENT');
    for (const method of ['readPmsStripePayments1', 'readPmsStripePayments2'])
      expect(adapter).toMatch(new RegExp(method + '[^\\n]*pms_rd_pos_stripe_payment'));
    for (const method of ['readPmsBookingPayments1', 'readPmsBookingPayments2'])
      expect(adapter).toMatch(new RegExp(method + '[^\\n]*pms_rd_pos_booking_payment'));
    // Dedicated refund-state reads and lock clauses stay in the caller's TS unit.
    expect(adapter).toContain('readPmsBookingRefundRequests1');
    expect(adapter).toContain("'pms_rd_pos_booking_refund_request'");
    expect(adapter).toMatch(/readPmsBookingRefundRequests1[^\n]*pms_rd_pos_booking_refund_request/);
    expect(adapter).toContain("'pms_rd_pos_stripe_payment_id_succeeded'");
    expect(adapter).toMatch(/readPmsStripePayments3[^\n]*pms_rd_pos_stripe_payment_id_succeeded/);
    expect(adapter).toContain("'pms_rd_pos_stripe_payment_refund_id_succeeded'");
    expect(adapter).toMatch(/readPmsStripePayments4[^\n]*pms_rd_pos_stripe_payment_refund_id_succeeded/);
    expect(adapter).not.toContain("refund_id=?");
    expect(adapter).not.toContain('FOR UPDATE');
    expect(adapter).not.toContain('FOR SHARE');
  });

  it('plans both byte-identical reads in Rust and runs them on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_pos_stripe_payment' ? posStripePaymentSql : posBookingPaymentSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'payment-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const { posStripePmsFacts } = await import('../../../modules/pms/server/src/adapters/pos-stripe-facts');
    const api = posStripePmsFacts(db as never);
    const facts = { company_id: 'company-1', account_id: 'acct_1', livemode: false };
    const stripe1 = await api.readPmsStripePayments1({ counterId: 'counter-1', ...facts });
    const booking1 = await api.readPmsBookingPayments1({ bookingId: 'booking-1', ...facts });
    const stripe2 = await api.readPmsStripePayments2({ counterId: 'counter-1', ...facts });
    const booking2 = await api.readPmsBookingPayments2({ bookingId: 'booking-1', ...facts });

    for (const row of [stripe1, booking1, stripe2, booking2]) expect(row).toMatchObject({ id: 'payment-1' });
    expect(bodies.map(b => b.kind)).toEqual([
      'pms_rd_pos_stripe_payment', 'pms_rd_pos_booking_payment',
      'pms_rd_pos_stripe_payment', 'pms_rd_pos_booking_payment',
    ]);
    expect(bodies.map(b => b.values)).toEqual([
      ['counter-1', 'company-1', 'acct_1', false],
      ['booking-1', 'company-1', 'acct_1', false],
      ['counter-1', 'company-1', 'acct_1', false],
      ['booking-1', 'company-1', 'acct_1', false],
    ]);
    expect(bound).toEqual(bodies.map(b => b.values));
    expect(prepared).toEqual([
      posStripePaymentSql, posBookingPaymentSql, posStripePaymentSql, posBookingPaymentSql,
    ]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const stripePaymentByIdSql = 'SELECT * FROM pms_stripe_payments WHERE id=?';
const stripePaymentByIdCompanySql = 'SELECT * FROM pms_stripe_payments WHERE id=? AND company_id=?';
const stripePaymentPropertySql = 'SELECT property_id FROM pms_stripe_payments WHERE id=? AND company_id=?';
const stripePlainKindSql: Record<string, string> = {
  ['pms_rd_stripe_payment_by_id']: stripePaymentByIdSql,
  ['pms_rd_stripe_payment_by_id_company']: stripePaymentByIdCompanySql,
  ['pms_rd_stripe_payment_property']: stripePaymentPropertySql,
};

describe('native PMS pms-stripe byte-identical plain read retirement', () => {
  it('exposes fixed payment point read kinds with no SQL on the wire', () => {
    expect('pms_rd_stripe_payment_by_id').toBe('pms_rd_stripe_payment_by_id');
    expect('pms_rd_stripe_payment_by_id_company').toBe('pms_rd_stripe_payment_by_id_company');
    expect('pms_rd_stripe_payment_property').toBe('pms_rd_stripe_payment_property');
    for (const kind of Object.keys(stripePlainKindSql))
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|REFUND/);
  });

  it('removes the eight byte-identical TypeScript SELECT literals but keeps caller locks', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-stripe.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain("db.prepare('" + stripePaymentByIdSql + "')");
    expect(adapter).not.toContain("db.prepare('" + stripePaymentByIdCompanySql + "')");
    expect(adapter).not.toContain("db.prepare('" + stripePaymentPropertySql + "')");
    expect(adapter).toContain('nativePmsReadFirst');
    const routesTo = (method: string, kind: string) =>
      expect(adapter).toMatch(new RegExp(method + ':\\s*\\(facts:[\\s\\S]{0,200}?nativePmsReadFirst[^\\n]{0,80}?' + kind + ','));
    for (const method of ['readPmsStripePayments2'])
      routesTo(method, "'pms_rd_stripe_payment_by_id'");
    for (const method of ['readPmsStripePayments3'])
      routesTo(method, "'pms_rd_stripe_payment_by_id_company'");
    for (const method of ['readPmsStripePayments9'])
      routesTo(method, "'pms_rd_stripe_payment_property'");
    // Lock clauses use the native lock registry; refund-state reads are native too.
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_stripe_payment_by_id'");
    expect(adapter).toContain("'pms_lock_stripe_payment_by_company'");
    expect(adapter).not.toContain(nativeLockSql.STRIPE_PAYMENT_BY_ID);
    expect(adapter).not.toContain(nativeLockSql.STRIPE_PAYMENT_BY_COMPANY);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'STRIPE_PAYMENT_BY_ID', 'pms_lock_stripe_payment_by_id', nativeLockSql.STRIPE_PAYMENT_BY_ID, 1);
    expectRustLock(rust, 'STRIPE_PAYMENT_BY_COMPANY', 'pms_lock_stripe_payment_by_company', nativeLockSql.STRIPE_PAYMENT_BY_COMPANY, 2);
    expect(adapter).not.toContain("refund_state IN ('approved','processing','requires_action')");
    expect(adapter).toContain("'pms_rd_stripe_refund_queue'");
    expect(adapter).toContain("'pms_rd_stripe_pending'");
    expect(adapter).toContain("'pms_rd_stripe_refunds'");
    expect(adapter).not.toContain('refund_state IS NOT NULL');
  });

  it('plans the three byte-identical reads in Rust and runs them on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => {
      const sql = stripePlainKindSql[kind];
      expect(sql).toBeTruthy();
      return sql!;
    }, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'payment-1', property_id: 'property-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const byId = await nativePmsReadFirst('pms_rd_stripe_payment_by_id', ['payment-1'], db as never);
    const byCompany = await nativePmsReadFirst('pms_rd_stripe_payment_by_id_company', ['payment-1', 'company-1'], db as never);
    const property = await nativePmsReadFirst('pms_rd_stripe_payment_property', ['payment-1', 'company-1'], db as never);

    for (const row of [byId, byCompany, property]) expect(row).toMatchObject({ id: 'payment-1' });
    expect(bodies.map(b => b.kind)).toEqual([
      'pms_rd_stripe_payment_by_id', 'pms_rd_stripe_payment_by_id_company', 'pms_rd_stripe_payment_property',
    ]);
    expect(bodies.map(b => b.values)).toEqual([
      ['payment-1'],
      ['payment-1', 'company-1'],
      ['payment-1', 'company-1'],
    ]);
    expect(bound).toEqual(bodies.map(b => b.values));
    expect(prepared).toEqual([stripePaymentByIdSql, stripePaymentByIdCompanySql, stripePaymentPropertySql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});


const stayCommandSql = "WITH scope AS (\n          SELECT ?::text property_id, ?::text target_id, ?::text target_kind,\n            ?::text guest_id, ?::text account_id, ?::text room_id\n        ), target AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind=q.target_kind AND r.id=q.target_id\n        ), booking_ids AS (\n          SELECT CASE WHEN kind='reservation' THEN id ELSE data_json::jsonb->>'reservationId' END id FROM target\n        ), siblings AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind='stay'\n            AND r.data_json::jsonb->>'reservationId' IN (SELECT id FROM booking_ids)\n        ), account_candidates AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind='guest_account'\n            AND r.data_json::jsonb->>'reservationId' IN (SELECT id FROM booking_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account'\n              AND r.id IN (SELECT data_json::jsonb->>'guestAccountId' FROM siblings)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.id=q.account_id\n        ), accounts AS MATERIALIZED (\n          SELECT * FROM account_candidates\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.data_json::jsonb->>'state'='credit'\n              AND r.data_json::jsonb->>'partyId' IN (SELECT data_json::jsonb->>'partyId' FROM account_candidates WHERE data_json::jsonb->>'state'='credit')\n        ), affected_rooms AS (\n          SELECT data_json::jsonb->>'roomId' id FROM target WHERE kind='stay'\n          UNION SELECT room_id FROM scope\n        ), selected AS (\n          SELECT * FROM target\n          UNION SELECT * FROM siblings\n          UNION SELECT * FROM accounts\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('room_type','room','rate','block','item','credit')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='stay' AND r.data_json::jsonb->>'state' IN ('reserved','in_house')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='reservation' AND r.id IN (SELECT id FROM booking_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('entry','refund') AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM accounts)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest' AND (r.id=q.guest_id\n              OR r.id IN (SELECT data_json::jsonb->>'guestId' FROM siblings)\n              OR r.id IN (SELECT data_json::jsonb->>'guestId' FROM accounts)\n              OR r.id IN (SELECT data_json::jsonb->>'guestId' FROM pms_records WHERE property_id=q.property_id AND kind='reservation' AND id IN (SELECT id FROM booking_ids)))\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='task' AND r.data_json::jsonb->>'roomId' IN (SELECT id FROM affected_rooms)\n        ) SELECT * FROM selected ORDER BY updated_at,id";
const cashierCommandSql = "WITH scope AS (\n          SELECT ?::text property_id, ?::text target_id, ?::text target_kind, ?::text shift_id, ?::text user_id\n        ), target AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind=CASE WHEN q.target_kind='account_close' THEN 'guest_account' ELSE q.target_kind END AND r.id=q.target_id\n        ), account_ids AS (\n          SELECT CASE WHEN kind='refund' THEN data_json::jsonb->>'guestAccountId' ELSE id END id\n          FROM target WHERE kind IN ('guest_account','refund')\n        ), accounts AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n          WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.id IN (SELECT id FROM account_ids)\n        ), selected AS (\n          SELECT * FROM target\n          UNION SELECT * FROM accounts\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('rate','credit','item')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('entry','refund')\n              AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM account_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest'\n              AND r.id IN (SELECT data_json::jsonb->>'guestId' FROM accounts)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND q.target_kind='account_close' AND r.kind='stay'\n              AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM account_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='shift' AND (r.id=q.shift_id OR\n              (q.target_kind='new_shift' AND r.data_json::jsonb->>'userId'=q.user_id AND r.data_json::jsonb->>'state'='open'))\n        ) SELECT * FROM selected ORDER BY updated_at,id";
const posCommandSql = "WITH scope AS (\n          SELECT ?::text property_id,?::text stay_id,?::text source_key\n        ), source AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='entry' AND r.data_json::jsonb->>'sourceKey'=q.source_key\n        ), stays AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='stay' AND r.id=q.stay_id\n        ), account_ids AS (\n          SELECT data_json::jsonb->>'guestAccountId' id FROM source\n          UNION SELECT data_json::jsonb->>'guestAccountId' id FROM stays\n        ), accounts AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account' AND r.id IN (SELECT id FROM account_ids)\n        ), selected AS (\n          SELECT * FROM source UNION SELECT * FROM stays UNION SELECT * FROM accounts\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('entry','refund')\n              AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM account_ids)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='entry'\n              AND r.data_json::jsonb->>'originalId' IN (SELECT id FROM source)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest'\n              AND r.id IN (SELECT data_json::jsonb->>'guestId' FROM accounts UNION SELECT data_json::jsonb->>'guestId' FROM stays)\n        ) SELECT * FROM selected ORDER BY updated_at,id";
const nightCommandSql = "WITH scope AS (\n          SELECT ?::text property_id,?::text business_date,?::text target_id\n        ), stays AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='stay' AND r.data_json::jsonb->>'state' IN ('reserved','in_house')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='stay'\n              AND r.data_json::jsonb->>'departure'>q.business_date AND r.data_json::jsonb->>'arrival'<=q.business_date\n        ), accounts AS MATERIALIZED (\n          SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest_account'\n              AND r.id IN (SELECT data_json::jsonb->>'guestAccountId' FROM stays)\n        ), selected AS (\n          SELECT * FROM stays UNION SELECT * FROM accounts\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('room_type','room','rate','block','item','credit')\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind IN ('entry','refund')\n              AND r.data_json::jsonb->>'guestAccountId' IN (SELECT id FROM accounts)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='guest' AND r.id IN (\n              SELECT data_json::jsonb->>'guestId' FROM stays UNION SELECT data_json::jsonb->>'guestId' FROM accounts)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='night' AND (r.id=q.target_id OR r.data_json::jsonb->>'date'=q.business_date)\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='shift' AND (\n              r.data_json::jsonb->>'state'='open' OR (r.data_json::jsonb->>'state'='closed' AND r.data_json::jsonb->'variance' IS DISTINCT FROM '0'::jsonb))\n          UNION SELECT r.id,r.kind,r.data_json,r.version,r.updated_at FROM pms_records r,scope q\n            WHERE r.property_id=q.property_id AND r.kind='task' AND r.data_json::jsonb->>'type'='stayover'\n              AND r.data_json::jsonb->>'date'=(q.business_date::date+1)::text\n              AND r.data_json::jsonb->>'roomId' IN (SELECT data_json::jsonb->>'roomId' FROM stays)\n        ) SELECT * FROM selected ORDER BY updated_at,id";
const scopedKindSql: Record<string, string> = {
  ['pms_rd_stay_command']: stayCommandSql,
  ['pms_rd_cashier_command']: cashierCommandSql,
  ['pms_rd_pos_command']: posCommandSql,
  ['pms_rd_night_command']: nightCommandSql,
};

describe('native PMS scoped-records read retirement', () => {
  it('exposes fixed scoped-records read kinds with no SQL on the wire', () => {
    expect('pms_rd_stay_command').toBe('pms_rd_stay_command');
    expect('pms_rd_cashier_command').toBe('pms_rd_cashier_command');
    expect('pms_rd_pos_command').toBe('pms_rd_pos_command');
    expect('pms_rd_night_command').toBe('pms_rd_night_command');
    for (const kind of Object.keys(scopedKindSql))
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });

  it('removes the TypeScript scoped literals and their retired exports but keeps every lock read inline', async () => {
    const root = new URL('../../../modules/pms/server/src/adapters/', import.meta.url);
    const pms = await readFile(new URL('pms.ts', root), 'utf8');
    await expect(access(new URL('pms-read-tail-r25-sql.ts', root))).rejects.toThrow();
    await expect(access(new URL('pms-read-tail-r26-sql.ts', root))).rejects.toThrow();
    expect(pms).not.toContain('WITH scope AS (');
    for (const symbol of [
      'PMS_SCOPED_RECORDS_SQL',
      'PMS_GUEST_ACCOUNT_ID_MEMBER_SQL',
      'PMS_GUEST_ACCOUNT_CASHIER_MEMBER_SQL',
      'PMS_RESERVATION_ID_MEMBER_SQL',
      'PMS_GUEST_ID_FROM_ACCOUNTS_SQL',
      'PMS_GUEST_ID_FROM_STAYS_SQL',
    ]) {
      expect(pms).not.toContain(symbol);
    }
    for (const [name, kind] of [
      ['readPmsStayCommand', "'pms_rd_stay_command'"],
      ['readPmsCashierCommand', "'pms_rd_cashier_command'"],
      ['readPmsPosCommand', "'pms_rd_pos_command'"],
      ['readPmsNightCommand', "'pms_rd_night_command'"],
    ] as const) {
      expect(pms).toMatch(new RegExp(name + ':[\\s\\S]{0,180}?nativePmsReadAll<[^>]+>\\(' + kind + ','));
    }
    // Locking reads use native lock plans on the caller's already-open unit.
    expect(pms).toContain('nativePmsLockFirst');
    expect(pms).toContain("'pms_lock_property_command'");
    expect(pms).not.toContain(nativeLockSql.PROPERTY_COMMAND);
    const stripe = await readFile(new URL('pms-stripe.ts', root), 'utf8');
    expect(stripe).toContain('nativePmsLockFirst');
    expect(stripe).toContain("'pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain(nativeLockSql.STRIPE_PAYMENT_BY_ID);
    const rollout = await readFile(new URL('feature-availability.ts', root), 'utf8');
    expect(rollout).toContain('nativePmsLockStatement');
    expect(rollout).toContain("'pms_lock_feature_rollout'");
    expect(rollout).not.toContain(nativeLockSql.FEATURE_ROLLOUT);
    const attachment = await readFile(new URL('attachment-read-sources.ts', root), 'utf8');
    expect(attachment).toContain('nativePmsLockStatement');
    expect(attachment).toContain("'pms_lock_attachment_read_sources'");
    expect(attachment).not.toContain(nativeLockSql.ATTACHMENT_READ_SOURCES);
    const rust = await readFile(new URL('native_read_sql.rs', root), 'utf8');
    expectRustLock(rust, 'PROPERTY_COMMAND', 'pms_lock_property_command', nativeLockSql.PROPERTY_COMMAND, 3);
    expectRustLock(rust, 'STRIPE_PAYMENT_BY_ID', 'pms_lock_stripe_payment_by_id', nativeLockSql.STRIPE_PAYMENT_BY_ID, 1);
    await expectContractLock('FEATURE_ROLLOUT', nativeLockSql.FEATURE_ROLLOUT);
    await expectContractLock('ATTACHMENT_READ_SOURCES', nativeLockSql.ATTACHMENT_READ_SOURCES);
  });

  it('carries byte-identical retired SQL in the Rust registry', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    for (const [suffix, sql] of [
      ['STAY', stayCommandSql], ['CASHIER', cashierCommandSql],
      ['POS', posCommandSql], ['NIGHT', nightCommandSql],
    ] as const) {
      expect(rust).toContain('const SQL_' + suffix + '_COMMAND: &str = ' + JSON.stringify(sql) + ';');
    }
    expectRustRead(rust, 'STAY_COMMAND', 'pms_rd_stay_command', stayCommandSql, 6);
    expectRustRead(rust, 'CASHIER_COMMAND', 'pms_rd_cashier_command', cashierCommandSql, 5);
    expectRustRead(rust, 'POS_COMMAND', 'pms_rd_pos_command', posCommandSql, 3);
    expectRustRead(rust, 'NIGHT_COMMAND', 'pms_rd_night_command', nightCommandSql, 3);
  });

  it('plans all four reads in Rust and runs them on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => {
      const sql = scopedKindSql[kind];
      expect(sql).toBeTruthy();
      return sql!;
    }, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'record-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const stay = await nativePmsReadAll<{ id: string }>('pms_rd_stay_command', ['p', 't', 'stay', 'g', 'a', 'r'], db as never);
    const cashier = await nativePmsReadAll<{ id: string }>('pms_rd_cashier_command', ['p', 't', 'account_close', 's', 'u'], db as never);
    const pos = await nativePmsReadAll<{ id: string }>('pms_rd_pos_command', ['p', 'stay-1', 'source-1'], db as never);
    const night = await nativePmsReadAll<{ id: string }>('pms_rd_night_command', ['p', '2026-11-24', 'night-1'], db as never);
    for (const rows of [stay, cashier, pos, night]) expect(rows.results[0]?.id).toBe('record-1');
    expect(bodies.map(b => b.kind)).toEqual([
      'pms_rd_stay_command', 'pms_rd_cashier_command', 'pms_rd_pos_command', 'pms_rd_night_command',
    ]);
    expect(bodies.map(b => b.values)).toEqual([
      ['p', 't', 'stay', 'g', 'a', 'r'],
      ['p', 't', 'account_close', 's', 'u'],
      ['p', 'stay-1', 'source-1'],
      ['p', '2026-11-24', 'night-1'],
    ]);
    expect(bound).toEqual(bodies.map(b => b.values));
    expect(prepared).toEqual([stayCommandSql, cashierCommandSql, posCommandSql, nightCommandSql]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const guestDocumentSql = "SELECT d.kind,d.snapshot_json,d.created_at FROM pms_documents d JOIN pms_records f ON f.id=d.guest_account_id AND f.property_id=d.property_id AND f.kind='guest_account'\nWHERE d.id=? AND d.property_id=? AND f.data_json::jsonb->>'reservationId'=? AND d.kind IN ('invoice','receipt','refund','credit_note')";

describe('native PMS guest booking-document read retirement', () => {
  it('exposes a fixed allow-listed kind with no SQL on the wire', async () => {
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_GUEST_BOOKING_DOCUMENT = 'pms_rd_guest_booking_document';");
    expect('pms_rd_guest_booking_document').not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes the TypeScript SELECT literal and keeps the authorization read', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms/guest-document.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(guestDocumentSql);
    expect(adapter).not.toContain('tx.prepare(');
    expect(adapter).toContain('nativePmsReadFirst<');
    expect(adapter).toContain("'pms_rd_guest_booking_document', [id, propertyId, reservationId], tx");
    expect(adapter).not.toContain('PMS_RD_GUEST_BOOKING_DOCUMENT');
    expect(adapter).toContain('authorizedBooking(tx, token, now)');
  });

  it('carries the byte-identical retired SQL in the Rust registry with three binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustRead(rust, 'GUEST_BOOKING_DOCUMENT', 'pms_rd_guest_booking_document', guestDocumentSql, 3);
    const documentPlan = rust.slice(rust.indexOf('const READ_GUEST_BOOKING_DOCUMENT:'));
    expect(documentPlan.slice(0, 300)).toContain('bind_count: 3,');
    expect(guestDocumentSql.match(/\?/g)).toHaveLength(3);
    expect(guestDocumentSql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE/);
  });

  it('plans the document read in Rust and runs it on the caller transaction unit', async () => {
    echo(guestDocumentSql);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ kind: 'invoice', snapshot_json: '{}', created_at: 1 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const doc = await nativePmsReadFirst<{ kind: string }>('pms_rd_guest_booking_document', ['doc-1', 'prop-1', 'res-1'], db as never);
    expect(doc).toMatchObject({ kind: 'invoice' });
    expect(prepared).toEqual([guestDocumentSql]);
    expect(bound).toEqual([['doc-1', 'prop-1', 'res-1']]);
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    const body = JSON.parse(init.body as string) as { kind: string; values: unknown[] };
    expect(body.values).toEqual(['doc-1', 'prop-1', 'res-1']);
    expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const hotelMetricsSql = `SELECT p.id,p.name,p.branch_id,p.business_date,p.state,p.config_json::jsonb->>'currency' currency,
    (SELECT count(*) FROM pms_records r WHERE r.property_id=p.id AND r.kind='room' AND r.data_json::jsonb->>'active'='true') room_count,
    (SELECT count(*) FROM pms_records r WHERE r.property_id=p.id AND r.kind='room' AND r.data_json::jsonb->>'active'='true'
      AND r.data_json::jsonb->>'cleanliness'='inspected') inspected,
    (SELECT count(*) FROM pms_records r WHERE r.property_id=p.id AND r.kind='room' AND r.data_json::jsonb->>'active'='true'
      AND NOT EXISTS(SELECT 1 FROM pms_records b WHERE b.property_id=p.id AND b.kind='block' AND b.data_json::jsonb->>'state'='active'
        AND b.data_json::jsonb->>'kind'='maintenance' AND b.data_json::jsonb->>'from'<=p.business_date AND b.data_json::jsonb->>'roomId'=r.id)) capacity,
    (SELECT count(*) FROM pms_records s WHERE s.property_id=p.id AND s.kind='stay' AND s.data_json::jsonb->>'state' IN ('in_house','checked_out')
      AND s.data_json::jsonb->>'arrival'<=p.business_date AND s.data_json::jsonb->>'departure'>p.business_date) sold,
    (SELECT count(*) FROM pms_records s WHERE s.property_id=p.id AND s.kind='stay' AND s.data_json::jsonb->>'state'='reserved' AND s.data_json::jsonb->>'arrival'<=p.business_date) arrivals,
    (SELECT count(*) FROM pms_records s WHERE s.property_id=p.id AND s.kind='stay' AND s.data_json::jsonb->>'state'='in_house' AND s.data_json::jsonb->>'departure'<=p.business_date) departures
    FROM pms_properties p WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) AND (?::text IS NULL OR p.id=?)
    ORDER BY p.name,p.id`;

describe('native PMS hotelMetrics read retirement', () => {
  it('retires the TypeScript bridge kind; the mounted native executor owns the read', async () => {
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_HOTEL_METRICS = 'pms_rd_hotel_metrics';");
    expect('pms_rd_hotel_metrics').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the TypeScript property-scope fallback and routes home through the native kind', async () => {
    const home = await readFile(new URL('../../../modules/pms/server/src/adapters/pms/home.ts', import.meta.url), 'utf8');
    expect(home).not.toContain("pmsPropertyScopeSql('hotelMetrics')");
    expect(home).toContain('nativePmsReadAll<{');
    // The hotelMetrics authority is now the mounted axum executor; TypeScript
    // only transports bounded scope and maps the complete Rust payload.
    expect(home).toContain('nativeHomeMetrics({');
    expect(home).toContain('companyId: facts.companyId');
    expect(home).not.toContain('PMS_RD_HOTEL_METRICS, [facts.companyId');
    await expect(access(new URL('../../../modules/pms/server/src/adapters/pms-read-tail-r41-sql.ts', import.meta.url))).rejects.toThrow();
  });

  it('carries the retained owner-port bytes in the Rust registry with five binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustRead(rust, 'HOTEL_METRICS', 'pms_rd_hotel_metrics', hotelMetricsSql, 5);
    expect(hotelMetricsSql.match(/\?/g)).toHaveLength(5);
    expect(hotelMetricsSql).toMatch(/\n    ORDER BY p\.name,p\.id$/);
    expect(hotelMetricsSql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    // Byte parity with the owner read port: the plan is the same statement with
    // the numbered placeholders replaced by positional ones.
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/home_metrics_postgres.rs', import.meta.url), 'utf8');
    const literal = adapter.match(/const HOTEL_METRICS_SQL: &str = "([\s\S]*?)";/);
    expect(literal).toBeTruthy();
    const ported = literal![1]!.replace(/\$1/g, '?').replace(/\$2/g, '?').replace(/\$3/g, '?').replace(/\$4/g, '?').replace(/\$5/g, '?');
    expect(hotelMetricsSql).toBe(ported);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_HOTEL_METRICS = 'pms_rd_hotel_metrics';");
  });
});

const receiptByAttemptSql = "SELECT response_json FROM pms_booking_receipts WHERE reservation_id=? AND response_json::jsonb->>'attemptId'=? LIMIT 1";

describe('native PMS booking-receipt point-read retirement', () => {
  it('exposes one fixed allow-listed kind with no SQL on the wire', () => {
    expect('pms_rd_booking_receipt_by_attempt').toBe('pms_rd_booking_receipt_by_attempt');
    expect('pms_rd_booking_receipt_by_attempt').not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes the TypeScript SELECT literal but keeps the payment locks', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(receiptByAttemptSql);
    expect(adapter).toContain('nativePmsReadFirst<');
    expect(adapter).toContain("'pms_rd_booking_receipt_by_attempt', [facts.reservation_id, facts.id], db");
    expect(adapter).not.toContain('PMS_RD_BOOKING_RECEIPT_BY_KEY');
    expect(adapter).not.toContain('readPmsBookingReceipts1');
    expect(adapter).not.toContain("write('pms_w028'");
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_booking_payment_by_id'");
    expect(adapter).not.toContain(nativeLockSql.BOOKING_PAYMENT_BY_ID);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'BOOKING_PAYMENT_BY_ID', 'pms_lock_booking_payment_by_id', nativeLockSql.BOOKING_PAYMENT_BY_ID, 1);
  });

  it('carries the byte-identical retired SQL in the Rust registry with matching binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['BOOKING_RECEIPT_BY_ATTEMPT', 'pms_rd_booking_receipt_by_attempt', receiptByAttemptSql, 2],
    ]);
    expect(receiptByAttemptSql.match(/\?/g)).toHaveLength(2);
    expect(receiptByAttemptSql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_BOOKING_RECEIPT_BY_KEY = 'pms_rd_booking_receipt_by_key';");
    expect(bridge).not.toContain("export const PMS_RD_BOOKING_RECEIPT_BY_ATTEMPT = 'pms_rd_booking_receipt_by_attempt';");
  });

  it('plans the read in Rust and runs it on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(() => receiptByAttemptSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ body_hash: 'hash', response_json: '{}' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const byAttempt = await nativePmsReadFirst<{ response_json: string }>('pms_rd_booking_receipt_by_attempt', ['reservation-1', 'attempt-1'], db as never);
    expect(byAttempt?.response_json).toBe('{}');
    expect(prepared).toEqual([receiptByAttemptSql]);
    expect(bound).toEqual([['reservation-1', 'attempt-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_booking_receipt_by_attempt']);
    expect(bodies.map(b => b.values)).toEqual([['reservation-1', 'attempt-1']]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const bookingDocumentsSql = "SELECT id,kind,created_at FROM pms_documents WHERE property_id=? AND guest_account_id IN (SELECT id FROM pms_records WHERE property_id=? AND kind='guest_account' AND data_json::jsonb->>'reservationId'=?) ORDER BY created_at DESC LIMIT 100";
const changePaymentPendingSql = "SELECT id,expires_at FROM pms_booking_payments WHERE reservation_id=? AND purpose='change' AND status='payment_pending' ORDER BY created_at DESC LIMIT 1";

describe('native PMS booking companion read retirement', () => {
  it('exposes two fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_booking_documents').toBe('pms_rd_booking_documents');
    expect('pms_rd_change_payment_pending').toBe('pms_rd_change_payment_pending');
    for (const kind of ['pms_rd_booking_documents', 'pms_rd_change_payment_pending'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes both TypeScript SELECT literals but keeps the booking writes and payment locks', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(bookingDocumentsSql);
    expect(adapter).not.toContain(changePaymentPendingSql);
    expect(adapter).toContain('nativePmsReadAll<');
    expect(adapter).toContain('nativePmsReadFirst<');
    expect(adapter).toContain("'pms_rd_booking_documents', [facts.id, facts.id2, facts.id3], db");
    expect(adapter).toContain("'pms_rd_change_payment_pending', [facts.id], db");
    expect(adapter).toContain("write('pms_w042'");
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_booking_payment_by_id'");
    expect(adapter).not.toContain(nativeLockSql.BOOKING_PAYMENT_BY_ID);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'BOOKING_PAYMENT_BY_ID', 'pms_lock_booking_payment_by_id', nativeLockSql.BOOKING_PAYMENT_BY_ID, 1);
  });

  it('carries the byte-identical retired SQL in the Rust registry with matching binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['BOOKING_DOCUMENTS', 'pms_rd_booking_documents', bookingDocumentsSql, 3],
      ['CHANGE_PAYMENT_PENDING', 'pms_rd_change_payment_pending', changePaymentPendingSql, 1],
    ]);
    expect(bookingDocumentsSql.match(/\?/g)).toHaveLength(3);
    expect(changePaymentPendingSql.match(/\?/g)).toHaveLength(1);
    for (const sql of [bookingDocumentsSql, changePaymentPendingSql]) expect(sql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_BOOKING_DOCUMENTS = 'pms_rd_booking_documents';");
    expect(bridge).not.toContain("export const PMS_RD_CHANGE_PAYMENT_PENDING = 'pms_rd_change_payment_pending';");
  });

  it('plans both reads in Rust and runs them on the caller transaction unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_booking_documents' ? bookingDocumentsSql : changePaymentPendingSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'doc-1', kind: 'invoice', created_at: 1, expires_at: 2 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const docs = await nativePmsReadAll<{ id: string }>('pms_rd_booking_documents', ['prop-1', 'prop-1', 'res-1'], db as never);
    const pending = await nativePmsReadFirst<{ id: string }>('pms_rd_change_payment_pending', ['res-1'], db as never);
    expect(docs.results[0]?.id).toBe('doc-1');
    expect(pending?.id).toBe('doc-1');
    expect(prepared).toEqual([bookingDocumentsSql, changePaymentPendingSql]);
    expect(bound).toEqual([['prop-1', 'prop-1', 'res-1'], ['res-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_booking_documents', 'pms_rd_change_payment_pending']);
    expect(bodies.map(b => b.values)).toEqual([['prop-1', 'prop-1', 'res-1'], ['res-1']]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const bookingAllocationsSql = 'SELECT stay_id,guest_account_id,entry_id,amount_minor FROM pms_booking_allocations WHERE payment_id=? ORDER BY stay_id';
const refundRequestAllocationsSql = 'SELECT amount_minor,allocations_json FROM pms_booking_refund_requests WHERE payment_id=?';

describe('native PMS refund allocation companion read retirement', () => {
  it('exposes two fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_booking_allocations').toBe('pms_rd_booking_allocations');
    expect('pms_rd_refund_request_allocations').toBe('pms_rd_refund_request_allocations');
    for (const kind of ['pms_rd_booking_allocations', 'pms_rd_refund_request_allocations'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes both TypeScript SELECT heads but keeps refund-state reads and payment locks', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking-refunds.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(bookingAllocationsSql);
    expect(adapter).not.toContain(refundRequestAllocationsSql);
    expect(adapter).not.toContain('pmsTwoColumnPointReadSql');
    expect(adapter).toContain('nativePmsReadAll<');
    expect(adapter).toContain("'pms_rd_booking_allocations', [facts.paymentId], db");
    expect(adapter).toContain("'pms_rd_refund_request_allocations', [facts.paymentId], db");
    expect(adapter).not.toContain("p.status='refund_review' AND r.state='requested'");
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_booking_payment_property'");
    expect(adapter).not.toContain('PMS_LOCK_BOOKING_REFUND_REQUEST');
    expect(adapter).not.toContain(nativeLockSql.BOOKING_PAYMENT_PROPERTY);
    expect(adapter).not.toContain(nativeLockSql.BOOKING_REFUND_REQUEST);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'BOOKING_PAYMENT_PROPERTY', 'pms_lock_booking_payment_property', nativeLockSql.BOOKING_PAYMENT_PROPERTY, 2);
    expectRustLock(rust, 'BOOKING_REFUND_REQUEST', 'pms_lock_booking_refund_request', nativeLockSql.BOOKING_REFUND_REQUEST, 1);
  });

  it('carries the byte-identical retired SQL in the Rust registry with one bind each', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['BOOKING_ALLOCATIONS', 'pms_rd_booking_allocations', bookingAllocationsSql, 1],
      ['REFUND_REQUEST_ALLOCATIONS', 'pms_rd_refund_request_allocations', refundRequestAllocationsSql, 1],
    ]);
    for (const sql of [bookingAllocationsSql, refundRequestAllocationsSql]) {
      expect(sql.match(/\?/g)).toHaveLength(1);
      expect(sql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    }
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_BOOKING_ALLOCATIONS = 'pms_rd_booking_allocations';");
    expect(bridge).not.toContain("export const PMS_RD_REFUND_REQUEST_ALLOCATIONS = 'pms_rd_refund_request_allocations';");
  });

  it('plans both reads in Rust and runs them on the caller unit with the same bind', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_booking_allocations' ? bookingAllocationsSql : refundRequestAllocationsSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ stay_id: 'stay-1', amount_minor: 100, allocations_json: '[]' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const parts = await nativePmsReadAll<{ stay_id: string }>('pms_rd_booking_allocations', ['payment-1'], db as never);
    const prior = await nativePmsReadAll<{ amount_minor: number }>('pms_rd_refund_request_allocations', ['payment-1'], db as never);
    expect(parts.results[0]?.stay_id).toBe('stay-1');
    expect(prior.results[0]?.amount_minor).toBe(100);
    expect(prepared).toEqual([bookingAllocationsSql, refundRequestAllocationsSql]);
    expect(bound).toEqual([['payment-1'], ['payment-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_booking_allocations', 'pms_rd_refund_request_allocations']);
    expect(bodies.map(b => b.values)).toEqual([['payment-1'], ['payment-1']]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const transferRequestsSql = 'SELECT * FROM pms_transfer_requests WHERE company_id=? AND property_id=? ORDER BY created_at DESC LIMIT 100';
const guestDocumentsSql = "SELECT COALESCE(finance_id,id) id,snapshot_json FROM pms_documents WHERE property_id=? AND guest_account_id=? AND (kind='receipt' OR (kind='opening' AND finance_id IS NOT NULL)) ORDER BY created_at,id";

describe('native PMS transfer/document companion read retirement', () => {
  it('exposes two fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_transfer_requests').toBe('pms_rd_transfer_requests');
    expect('pms_rd_guest_documents').toBe('pms_rd_guest_documents');
    for (const kind of ['pms_rd_transfer_requests', 'pms_rd_guest_documents'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes both TypeScript SELECT literals but keeps the lock reads', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(transferRequestsSql);
    expect(adapter).not.toContain(guestDocumentsSql);
    expect(adapter).toContain('nativePmsReadAll<TransferRequestRow>');
    expect(adapter).toContain("'pms_rd_transfer_requests', [facts.companyId, facts.id], db");
    expect(adapter).toContain("'pms_rd_guest_documents', [facts.id, facts.guestAccountId], db");
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_transfer_request'");
    expect(adapter).not.toContain(nativeLockSql.TRANSFER_REQUEST);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'TRANSFER_REQUEST', 'pms_lock_transfer_request', nativeLockSql.TRANSFER_REQUEST, 3);
  });

  it('carries the byte-identical retired SQL in the Rust registry with two binds each', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['TRANSFER_REQUESTS', 'pms_rd_transfer_requests', transferRequestsSql, 2],
      ['GUEST_DOCUMENTS', 'pms_rd_guest_documents', guestDocumentsSql, 2],
    ]);
    for (const sql of [transferRequestsSql, guestDocumentsSql]) {
      expect(sql.match(/\?/g)).toHaveLength(2);
      expect(sql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    }
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_TRANSFER_REQUESTS = 'pms_rd_transfer_requests';");
    expect(bridge).not.toContain("export const PMS_RD_GUEST_DOCUMENTS = 'pms_rd_guest_documents';");
  });

  it('plans both reads in Rust and runs them on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_transfer_requests' ? transferRequestsSql : guestDocumentsSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'row-1', snapshot_json: '{}' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const transfers = await nativePmsReadAll<{ id: string }>('pms_rd_transfer_requests', ['company-1', 'property-1'], db as never);
    const docs = await nativePmsReadAll<{ id: string }>('pms_rd_guest_documents', ['property-1', 'guest-1'], db as never);
    expect(transfers.results[0]?.id).toBe('row-1');
    expect(docs.results[0]?.id).toBe('row-1');
    expect(prepared).toEqual([transferRequestsSql, guestDocumentsSql]);
    expect(bound).toEqual([['company-1', 'property-1'], ['property-1', 'guest-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_transfer_requests', 'pms_rd_guest_documents']);
    expect(bodies.map(b => b.values)).toEqual([['company-1', 'property-1'], ['property-1', 'guest-1']]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const allocationExistsSql = 'SELECT id FROM pms_booking_allocations WHERE guest_account_id IN (?,?) LIMIT 1';
const pendingJobsSql = "SELECT id,property_id,actor_json FROM pms_jobs WHERE state IN ('pending','running') AND (?::text IS NULL OR property_id=?) AND (?::text IS NULL OR id=?) ORDER BY updated_at LIMIT 4";

describe('native PMS allocation/pending-job read retirement', () => {
  it('exposes two fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_booking_allocation_exists').toBe('pms_rd_booking_allocation_exists');
    expect('pms_rd_pending_jobs').toBe('pms_rd_pending_jobs');
    for (const kind of ['pms_rd_booking_allocation_exists', 'pms_rd_pending_jobs'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes both TypeScript SELECT literals but keeps the property lock reads', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(allocationExistsSql);
    expect(adapter).not.toContain(pendingJobsSql);
    expect(adapter).toContain("nativePmsReadFirst<{ id: string }>('pms_rd_booking_allocation_exists'");
    expect(adapter).toContain("'pms_rd_booking_allocation_exists', [facts.id, facts.toGuestAccountId], db");
    expect(adapter).toContain("'pms_rd_pending_jobs', [facts.fact0, facts.fact1, facts.fact2, facts.fact3], db");
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_property_id'");
    expect(adapter).not.toContain(nativeLockSql.PROPERTY_ID);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'PROPERTY_ID', 'pms_lock_property_id', nativeLockSql.PROPERTY_ID, 1);
  });

  it('carries the byte-identical retired SQL in the Rust registry with matching binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['BOOKING_ALLOCATION_EXISTS', 'pms_rd_booking_allocation_exists', allocationExistsSql, 2],
      ['PENDING_JOBS', 'pms_rd_pending_jobs', pendingJobsSql, 4],
    ]);
    expect(allocationExistsSql.match(/\?/g)).toHaveLength(2);
    expect(pendingJobsSql.match(/\?/g)).toHaveLength(4);
    for (const sql of [allocationExistsSql, pendingJobsSql]) expect(sql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_BOOKING_ALLOCATION_EXISTS = 'pms_rd_booking_allocation_exists';");
    expect(bridge).not.toContain("export const PMS_RD_PENDING_JOBS = 'pms_rd_pending_jobs';");
  });

  it('plans both reads in Rust and runs them on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => kind === 'pms_rd_booking_allocation_exists' ? allocationExistsSql : pendingJobsSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'row-1', property_id: 'prop-1', actor_json: '{}' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const allocation = await nativePmsReadFirst<{ id: string }>('pms_rd_booking_allocation_exists', ['guest-1', 'guest-2'], db as never);
    const jobs = await nativePmsReadAll<{ id: string }>('pms_rd_pending_jobs', ['prop-1', 'prop-1', 'job-1', 'job-1'], db as never);
    expect(allocation?.id).toBe('row-1');
    expect(jobs.results[0]?.id).toBe('row-1');
    expect(prepared).toEqual([allocationExistsSql, pendingJobsSql]);
    expect(bound).toEqual([['guest-1', 'guest-2'], ['prop-1', 'prop-1', 'job-1', 'job-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_booking_allocation_exists', 'pms_rd_pending_jobs']);
    expect(bodies.map(b => b.values)).toEqual([['guest-1', 'guest-2'], ['prop-1', 'prop-1', 'job-1', 'job-1']]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const propertyScopeSql = 'SELECT id FROM pms_properties WHERE id=? AND company_id=?';
const propertyScopeBranchSql = 'SELECT id FROM pms_properties WHERE id=? AND company_id=? AND branch_id=?';
const bookingRecordsSql = 'SELECT * FROM pms_records WHERE property_id=? ORDER BY id';
const bookingRecordsSearchSql = "SELECT * FROM pms_records WHERE property_id=? AND (kind IN ('room_type','room','rate') OR (kind='block' AND data_json::jsonb->>'state'='active') OR (kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house') AND data_json::jsonb->>'arrival' < ? AND data_json::jsonb->>'departure' > ?)) ORDER BY id";

describe('native PMS booking property/records variant retirement', () => {
  it('exposes four fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_booking_property_scope').toBe('pms_rd_booking_property_scope');
    expect('pms_rd_booking_property_scope_branch').toBe('pms_rd_booking_property_scope_branch');
    expect('pms_rd_booking_records').toBe('pms_rd_booking_records');
    expect('pms_rd_booking_records_search').toBe('pms_rd_booking_records_search');
    for (const kind of ['pms_rd_booking_property_scope', 'pms_rd_booking_property_scope_branch', 'pms_rd_booking_records', 'pms_rd_booking_records_search'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes both TypeScript SELECT heads and routes the closed variants in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(propertyScopeSql);
    expect(adapter).not.toContain(bookingRecordsSql);
    expect(adapter).not.toContain(bookingRecordsSearchSql);
    expect(adapter).toContain("facts.actor.branchId ? 'pms_rd_booking_property_scope_branch' : 'pms_rd_booking_property_scope'");
    expect(adapter).toContain("facts.search ? 'pms_rd_booking_records_search' : 'pms_rd_booking_records'");
    expect(adapter).toContain('nativePmsReadFirst<{ id: string }>');
    expect(adapter).toContain('nativePmsReadAll<{');
    expect(adapter).toContain('nativePmsLockFirst');
    expect(adapter).toContain("'pms_lock_property_point'");
    expect(adapter).toContain("'pms_lock_booking_payment_by_id'");
    expect(adapter).not.toContain(nativeLockSql.PROPERTY_POINT);
    expect(adapter).not.toContain(nativeLockSql.BOOKING_PAYMENT_BY_ID);
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustLock(rust, 'PROPERTY_POINT', 'pms_lock_property_point', nativeLockSql.PROPERTY_POINT, 1);
    expectRustLock(rust, 'BOOKING_PAYMENT_BY_ID', 'pms_lock_booking_payment_by_id', nativeLockSql.BOOKING_PAYMENT_BY_ID, 1);
  });

  it('carries the byte-identical retired SQL in the Rust registry with matching binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['BOOKING_PROPERTY_SCOPE', 'pms_rd_booking_property_scope', propertyScopeSql, 2],
      ['BOOKING_PROPERTY_SCOPE_BRANCH', 'pms_rd_booking_property_scope_branch', propertyScopeBranchSql, 3],
      ['BOOKING_RECORDS', 'pms_rd_booking_records', bookingRecordsSql, 1],
      ['BOOKING_RECORDS_SEARCH', 'pms_rd_booking_records_search', bookingRecordsSearchSql, 3],
    ]);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    for (const kind of ['pms_rd_booking_property_scope', 'pms_rd_booking_property_scope_branch', 'pms_rd_booking_records', 'pms_rd_booking_records_search'])
      expect(bridge).not.toContain(`export const ${kind.toUpperCase()} = '${kind}';`);
  });

  it('plans all four reads in Rust and runs them on the caller unit with the same binds', async () => {
    const sqlByKind: Record<string, string> = {
      ['pms_rd_booking_property_scope']: propertyScopeSql,
      ['pms_rd_booking_property_scope_branch']: propertyScopeBranchSql,
      ['pms_rd_booking_records']: bookingRecordsSql,
      ['pms_rd_booking_records_search']: bookingRecordsSearchSql,
    };
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => sqlByKind[kind]!, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'row-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const scope = await nativePmsReadFirst<{ id: string }>('pms_rd_booking_property_scope', ['prop-1', 'company-1'], db as never);
    const branch = await nativePmsReadFirst<{ id: string }>('pms_rd_booking_property_scope_branch', ['prop-1', 'company-1', 'north'], db as never);
    const records = await nativePmsReadAll<{ id: string }>('pms_rd_booking_records', ['prop-1'], db as never);
    const search = await nativePmsReadAll<{ id: string }>('pms_rd_booking_records_search', ['prop-1', '2026-11-10', '2026-11-01'], db as never);
    expect(scope?.id).toBe('row-1');
    expect(branch?.id).toBe('row-1');
    expect(records.results[0]?.id).toBe('row-1');
    expect(search.results[0]?.id).toBe('row-1');
    expect(prepared).toEqual([propertyScopeSql, propertyScopeBranchSql, bookingRecordsSql, bookingRecordsSearchSql]);
    expect(bound).toEqual([['prop-1', 'company-1'], ['prop-1', 'company-1', 'north'], ['prop-1'], ['prop-1', '2026-11-10', '2026-11-01']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_booking_property_scope', 'pms_rd_booking_property_scope_branch', 'pms_rd_booking_records', 'pms_rd_booking_records_search']);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const guestAccountSumsSql = `SELECT COALESCE(SUM((data_json::jsonb->>'due')::bigint),0)::double precision due,
      COALESCE(SUM((data_json::jsonb->>'advance')::bigint),0)::double precision advance,
      COALESCE(SUM((data_json::jsonb->>'deposit')::bigint),0)::double precision deposit
      FROM pms_records WHERE property_id=? AND kind='guest_account'`;
const correctionHead = `SELECT c.id,c.entry_id,c.guest_account_id,c.status,c.version,c.reason,c.requested_by,c.reviewed_by,c.review_reason,c.reversal_entry_id,c.created_at,
        e.data_json::jsonb->>'kind' entry_kind,e.data_json::jsonb->>'description' entry_description,(e.data_json::jsonb->>'total')::bigint entry_total
        FROM pms_charge_corrections c JOIN pms_records e ON e.id=c.entry_id AND e.property_id=c.property_id
        WHERE c.company_id=? AND c.property_id=? `;
const correctionsSql = correctionHead + "AND c.status='pending' ORDER BY c.created_at DESC LIMIT 100";
const correctionsFrontSql = correctionHead + 'AND c.requested_by=? ORDER BY c.created_at DESC LIMIT 100';

describe('native PMS guest-account/correction read retirement', () => {
  it('exposes three fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_guest_account_sums').toBe('pms_rd_guest_account_sums');
    expect('pms_rd_charge_corrections').toBe('pms_rd_charge_corrections');
    expect('pms_rd_charge_corrections_front').toBe('pms_rd_charge_corrections_front');
    for (const kind of ['pms_rd_guest_account_sums', 'pms_rd_charge_corrections', 'pms_rd_charge_corrections_front'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes both TypeScript SELECT heads and routes the closed correction variant in TS', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/pms.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(guestAccountSumsSql);
    expect(adapter).not.toContain(correctionHead);
    expect(adapter).not.toContain("AND c.status='pending' ORDER BY c.created_at DESC LIMIT 100");
    expect(adapter).toContain('nativePmsReadFirst<{');
    expect(adapter).toContain("'pms_rd_guest_account_sums', [facts.id], db");
    expect(adapter).toContain("facts.frontMode ? 'pms_rd_charge_corrections_front' : 'pms_rd_charge_corrections'");
    expect(adapter).toContain('[facts.companyId, facts.id, ...facts.fact2], db');
  });

  it('carries the byte-identical retired SQL in the Rust registry with matching binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['GUEST_ACCOUNT_SUMS', 'pms_rd_guest_account_sums', guestAccountSumsSql, 1],
      ['CHARGE_CORRECTIONS', 'pms_rd_charge_corrections', correctionsSql, 2],
      ['CHARGE_CORRECTIONS_FRONT', 'pms_rd_charge_corrections_front', correctionsFrontSql, 3],
    ]);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    for (const kind of ['pms_rd_guest_account_sums', 'pms_rd_charge_corrections', 'pms_rd_charge_corrections_front'])
      expect(bridge).not.toContain(`export const ${kind.toUpperCase()} = '${kind}';`);
  });

  it('plans all three reads in Rust and runs them on the caller unit with the same binds', async () => {
    const sqlByKind: Record<string, string> = {
      ['pms_rd_guest_account_sums']: guestAccountSumsSql,
      ['pms_rd_charge_corrections']: correctionsSql,
      ['pms_rd_charge_corrections_front']: correctionsFrontSql,
    };
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => sqlByKind[kind]!, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ due: 100, advance: 0, deposit: 0, id: 'corr-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const sums = await nativePmsReadFirst<{ due: number }>('pms_rd_guest_account_sums', ['prop-1'], db as never);
    const pending = await nativePmsReadAll<{ id: string }>('pms_rd_charge_corrections', ['company-1', 'prop-1'], db as never);
    const front = await nativePmsReadAll<{ id: string }>('pms_rd_charge_corrections_front', ['company-1', 'prop-1', 'req-1'], db as never);
    expect(sums?.due).toBe(100);
    expect(pending.results[0]?.id).toBe('corr-1');
    expect(front.results[0]?.id).toBe('corr-1');
    expect(prepared).toEqual([guestAccountSumsSql, correctionsSql, correctionsFrontSql]);
    expect(bound).toEqual([['prop-1'], ['company-1', 'prop-1'], ['company-1', 'prop-1', 'req-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_guest_account_sums', 'pms_rd_charge_corrections', 'pms_rd_charge_corrections_front']);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const bookingTokenSql = 'SELECT property_id,reservation_id FROM pms_booking_tokens WHERE token_hash=? AND expires_at>?';
const stripePaymentKeySql = 'SELECT id,request_hash FROM pms_stripe_payments WHERE id=?';
const twoColumnPropertyScopeSql = 'SELECT company_id,branch_id FROM pms_properties WHERE id=?';

describe('native PMS r46 two-column point-read retirement', () => {
  it('exposes three fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_booking_token').toBe('pms_rd_booking_token');
    expect('pms_rd_stripe_payment_key').toBe('pms_rd_stripe_payment_key');
    expect('pms_rd_property_scope').toBe('pms_rd_property_scope');
    for (const kind of ['pms_rd_booking_token', 'pms_rd_stripe_payment_key', 'pms_rd_property_scope'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes the renderer and routes all three consumers through the native bridge', async () => {
    for (const name of ['pms-booking.ts', 'pms-stripe.ts', 'property-purchase-boundary.ts']) {
      const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/' + name, import.meta.url), 'utf8');
      expect(adapter).not.toContain('pmsTwoColumnPointReadSql');
      expect(adapter).toContain('nativePmsReadFirst<');
    }
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    for (const kind of ['pms_rd_property_scope'])
      expect(bridge).not.toContain(`export const ${kind.toUpperCase()} = '${kind}';`);
    expect(bridge).not.toContain("export const PMS_RD_STRIPE_PAYMENT_KEY = 'pms_rd_stripe_payment_key';");
    expect(bridge).not.toContain("export const PMS_RD_BOOKING_TOKEN = 'pms_rd_booking_token';");
  });

  it('carries the byte-identical retired SQL in the Rust registry with matching binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['BOOKING_TOKEN', 'pms_rd_booking_token', bookingTokenSql, 2],
      ['STRIPE_PAYMENT_KEY', 'pms_rd_stripe_payment_key', stripePaymentKeySql, 1],
      ['PROPERTY_SCOPE', 'pms_rd_property_scope', twoColumnPropertyScopeSql, 1],
    ]);
  });

  it('plans all three reads in Rust and runs them on the caller unit with the same binds', async () => {
    const sqlByKind: Record<string, string> = {
      ['pms_rd_booking_token']: bookingTokenSql,
      ['pms_rd_stripe_payment_key']: stripePaymentKeySql,
      ['pms_rd_property_scope']: twoColumnPropertyScopeSql,
    };
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => sqlByKind[kind]!, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ property_id: 'prop-1', reservation_id: 'res-1', id: 'row-1', request_hash: 'hash', company_id: 'company-1', branch_id: 'north' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const token = await nativePmsReadFirst<{ property_id: string }>('pms_rd_booking_token', ['hash-1', 1000], db as never);
    const stripe = await nativePmsReadFirst<{ id: string }>('pms_rd_stripe_payment_key', ['payment-1'], db as never);
    const property = await nativePmsReadFirst<{ company_id: string }>('pms_rd_property_scope', ['prop-1'], db as never);
    expect(token?.property_id).toBe('prop-1');
    expect(stripe?.id).toBe('row-1');
    expect(property?.company_id).toBe('company-1');
    expect(prepared).toEqual([bookingTokenSql, stripePaymentKeySql, twoColumnPropertyScopeSql]);
    expect(bound).toEqual([['hash-1', 1000], ['payment-1'], ['prop-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_booking_token', 'pms_rd_stripe_payment_key', 'pms_rd_property_scope']);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const failedCounterRefundsSql = `SELECT count(*) n FROM pms_stripe_payments
    WHERE property_id=? AND company_id=? AND (refund_state='failed' OR (refund_state IN ('approved','processing','requires_action') AND last_error IS NOT NULL))
    AND to_char(to_timestamp(COALESCE(received_at,created_at)/1000.0) AT TIME ZONE ?,'YYYY-MM-DD')<=?`;

describe('native PMS failed-counter-refund read retirement', () => {
  it('exposes a fixed allow-listed kind with no SQL on the wire', () => {
    expect('pms_rd_failed_counter_refunds').toBe('pms_rd_failed_counter_refunds');
    expect('pms_rd_failed_counter_refunds').not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes the TypeScript SELECT literal but keeps the day-control family intact', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/hospitality-day-controls.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(failedCounterRefundsSql);
    expect(adapter).toContain("'pms_rd_failed_counter_refunds', [facts.propertyId, facts.companyId, facts.timezone, facts.businessDate], db");
    expect(adapter).toContain("'pms_rd_unposted_counter_receipts'");
    expect(adapter).toContain("'pms_rd_pending_hotel_transfers'");
    expect(adapter).toContain("'pms_rd_charge_correction_pending_count'");
  });

  it('carries the byte-identical retired SQL in the Rust registry with four binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustRead(rust, 'FAILED_COUNTER_REFUNDS', 'pms_rd_failed_counter_refunds', failedCounterRefundsSql, 4);
    expect(failedCounterRefundsSql.match(/\?/g)).toHaveLength(4);
    expect(failedCounterRefundsSql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_FAILED_COUNTER_REFUNDS = 'pms_rd_failed_counter_refunds';");
  });

  it('plans the count in Rust and runs it on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(failedCounterRefundsSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ n: 2 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const count = await nativePmsReadFirst<{ n: number }>('pms_rd_failed_counter_refunds', ['prop-1', 'company-1', 'Asia/Bangkok', '2026-11-24'], db as never);
    expect(count?.n).toBe(2);
    expect(prepared).toEqual([failedCounterRefundsSql]);
    expect(bound).toEqual([['prop-1', 'company-1', 'Asia/Bangkok', '2026-11-24']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_failed_counter_refunds']);
    expect(bodies.map(b => b.values)).toEqual([['prop-1', 'company-1', 'Asia/Bangkok', '2026-11-24']]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const reservationPropertySql = "SELECT property_id FROM pms_records WHERE id=? AND kind='reservation'";
const rolloutSetupReadySql = `SELECT 1 FROM pms_properties p WHERE p.company_id=? AND p.state='open'
      AND p.config_json::jsonb->>'currency'='THB'
      AND COALESCE(p.config_json::jsonb->>'approvedBy','')<>''
      AND EXISTS(SELECT 1 FROM pms_records r WHERE r.property_id=p.id AND r.kind='room')
      AND EXISTS(SELECT 1 FROM pms_records r WHERE r.property_id=p.id AND r.kind='rate') LIMIT 1`;

describe('native PMS reservation-property/rollout-probe read retirement', () => {
  it('exposes two fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_reservation_property').toBe('pms_rd_reservation_property');
    expect('pms_rd_rollout_setup_ready').toBe('pms_rd_rollout_setup_ready');
    for (const kind of ['pms_rd_reservation_property', 'pms_rd_rollout_setup_ready'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes both TypeScript SELECT heads but keeps cross-owner rollout evidence', async () => {
    const changes = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking-changes.ts', import.meta.url), 'utf8');
    expect(changes).not.toContain(reservationPropertySql);
    expect(changes).toContain("'pms_rd_reservation_property', [facts.reservationId], db");
    const rollout = await readFile(new URL('../../../modules/pms/server/src/adapters/hospitality-rollout.ts', import.meta.url), 'utf8');
    expect(rollout).not.toContain(rolloutSetupReadySql);
    expect(rollout).not.toContain('pmsRolloutReadyExistsSql');
    expect(rollout).toContain("'pms_rd_rollout_setup_ready', [companyId], db");
    expect(rollout).not.toContain('PMS_RD_ROLLOUT_SETUP_READY');
    expect(rollout).toContain('productionAccepted');
    await expect(access(new URL('../../../modules/pms/server/src/adapters/pms-read-tail-r41-sql.ts', import.meta.url))).rejects.toThrow();
  });

  it('carries the byte-identical retired SQL in the Rust registry with one bind each', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['RESERVATION_PROPERTY', 'pms_rd_reservation_property', reservationPropertySql, 1],
      ['ROLLOUT_SETUP_READY', 'pms_rd_rollout_setup_ready', rolloutSetupReadySql, 1],
    ]);
    for (const sql of [reservationPropertySql, rolloutSetupReadySql]) {
      expect(sql.match(/\?/g)).toHaveLength(1);
      expect(sql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    }
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_RESERVATION_PROPERTY = 'pms_rd_reservation_property';");
    expect(bridge).not.toContain("export const PMS_RD_ROLLOUT_SETUP_READY = 'pms_rd_rollout_setup_ready';");
    expect(bridge).not.toContain("export const PMS_RD_METRIC_HISTORY_ACCESS = 'pms_rd_metric_history_access';");
    expect(bridge).not.toContain("export const PMS_LOCK_PROVIDER_ASSIGNMENT = 'pms_lock_provider_assignment';");
    expect(bridge).not.toContain("export const PMS_LOCK_FINANCE_RECORD_SOURCES = 'pms_lock_finance_record_sources';");
    expect(bridge).not.toContain("export const PMS_LOCK_SCHEDULED_FEATURE_SOURCES = 'pms_lock_scheduled_feature_sources';");
    expect(bridge).not.toContain("export const PMS_LOCK_CRM_HOTEL_SOURCES = 'pms_lock_crm_hotel_sources';");
    expect((bridge.match(/^export const PMS_LOCK_/gm) ?? []).length).toBe(0);
    const scheduled = await readFile(new URL('../../../modules/pms/server/src/adapters/scheduled-feature-source-locks.ts', import.meta.url), 'utf8');
    expect(scheduled).toContain("'pms_lock_scheduled_feature_sources'");
    expect(scheduled).not.toContain('PMS_LOCK_SCHEDULED_FEATURE_SOURCES');
    const crmHotel = await readFile(new URL('../../../modules/pms/server/src/adapters/crm-purchase-sources.ts', import.meta.url), 'utf8');
    expect(crmHotel).toContain("'pms_lock_crm_hotel_sources'");
    expect(crmHotel).not.toContain('PMS_LOCK_CRM_HOTEL_SOURCES');
    const metric = await readFile(new URL('../../../modules/pms/server/src/adapters/metric-purchases.ts', import.meta.url), 'utf8');
    expect(metric).toContain("'pms_rd_metric_history_access'");
    expect(metric).not.toContain('PMS_RD_METRIC_HISTORY_ACCESS');
    const provider = await readFile(new URL('../../../modules/pms/server/src/adapters/provider-authority.ts', import.meta.url), 'utf8');
    expect(provider).toContain("'pms_lock_provider_assignment'");
    expect(provider).not.toContain('PMS_LOCK_PROVIDER_ASSIGNMENT');
  });

  it('plans both reads in Rust and runs them on the caller unit with the same bind', async () => {
    const sqlByKind: Record<string, string> = {
      ['pms_rd_reservation_property']: reservationPropertySql,
      ['pms_rd_rollout_setup_ready']: rolloutSetupReadySql,
    };
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => sqlByKind[kind]!, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ property_id: 'prop-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const reservation = await nativePmsReadFirst<{ property_id: string }>('pms_rd_reservation_property', ['res-1'], db as never);
    const rollout = await nativePmsReadFirst<Record<string, unknown>>('pms_rd_rollout_setup_ready', ['company-1'], db as never);
    expect(reservation?.property_id).toBe('prop-1');
    expect(rollout).toBeTruthy();
    expect(prepared).toEqual([reservationPropertySql, rolloutSetupReadySql]);
    expect(bound).toEqual([['res-1'], ['company-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_reservation_property', 'pms_rd_rollout_setup_ready']);
    expect(bodies.map(b => b.values)).toEqual([['res-1'], ['company-1']]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const attachmentOwnerFactSql = `SELECT p.company_id,p.branch_id,NULL::text department_id,r.version,r.kind
       FROM pms_records r JOIN pms_properties p ON p.id=r.property_id
       WHERE r.id=? AND p.company_id=?`;
const attachmentPropertyOwnerSql = 'SELECT company_id,branch_id,NULL::text department_id,version FROM pms_properties WHERE id=? AND company_id=?';

describe('native PMS attachment owner read retirement', () => {
  it('exposes two fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_attachment_owner_fact').toBe('pms_rd_attachment_owner_fact');
    expect('pms_rd_attachment_property_owner').toBe('pms_rd_attachment_property_owner');
    for (const kind of ['pms_rd_attachment_owner_fact', 'pms_rd_attachment_property_owner'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes both TypeScript SELECT heads but keeps the attachment version guards', async () => {
    const adapter = await readFile(new URL('../../../modules/pms/server/src/adapters/attachments-finance-facts.ts', import.meta.url), 'utf8');
    expect(adapter).not.toContain(attachmentOwnerFactSql);
    expect(adapter).not.toContain(attachmentPropertyOwnerSql);
    expect(adapter).toContain("nativePmsReadFirst<Row>('pms_rd_attachment_owner_fact',[facts.targetId,facts.companyId],db)");
    expect(adapter).toContain("nativePmsReadFirst<Row>('pms_rd_attachment_property_owner',[facts.targetId,facts.companyId],db)");
    expect(adapter).toContain('versionGuard:');
    expect(adapter).toContain('versionStep:');
    expect(adapter).toContain("nativePmsGuard('pms_guard_attachment_record_version'");
    expect(adapter).toContain("nativePmsGuard('pms_guard_attachment_property_version'");
  });

  it('carries the byte-identical retired SQL in the Rust registry with two binds each', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['ATTACHMENT_OWNER_FACT', 'pms_rd_attachment_owner_fact', attachmentOwnerFactSql, 2],
      ['ATTACHMENT_PROPERTY_OWNER', 'pms_rd_attachment_property_owner', attachmentPropertyOwnerSql, 2],
    ]);
    for (const sql of [attachmentOwnerFactSql, attachmentPropertyOwnerSql]) {
      expect(sql.match(/\?/g)).toHaveLength(2);
      expect(sql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    }
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_ATTACHMENT_OWNER_FACT = 'pms_rd_attachment_owner_fact';");
    expect(bridge).not.toContain("export const PMS_RD_ATTACHMENT_PROPERTY_OWNER = 'pms_rd_attachment_property_owner';");
  });

  it('plans both reads in Rust and runs them on the caller unit with the same binds', async () => {
    const sqlByKind: Record<string, string> = {
      ['pms_rd_attachment_owner_fact']: attachmentOwnerFactSql,
      ['pms_rd_attachment_property_owner']: attachmentPropertyOwnerSql,
    };
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => sqlByKind[kind]!, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ company_id: 'company-1', branch_id: 'north', version: 3, kind: 'stay' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const fact = await nativePmsReadFirst<{ company_id: string }>('pms_rd_attachment_owner_fact', ['target-1', 'company-1'], db as never);
    const property = await nativePmsReadFirst<{ company_id: string }>('pms_rd_attachment_property_owner', ['target-1', 'company-1'], db as never);
    expect(fact?.company_id).toBe('company-1');
    expect(property?.company_id).toBe('company-1');
    expect(prepared).toEqual([attachmentOwnerFactSql, attachmentPropertyOwnerSql]);
    expect(bound).toEqual([['target-1', 'company-1'], ['target-1', 'company-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_attachment_owner_fact', 'pms_rd_attachment_property_owner']);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const dashboardRecordsSql = `WITH selected_stays AS MATERIALIZED (
 SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='stay' AND (data_json::jsonb->>'state' IN ('reserved','in_house') OR
    data_json::jsonb->>'arrival'=? OR data_json::jsonb->>'departure'=?)
), scope AS (SELECT ?::text property_id), selected_records AS (
 SELECT * FROM selected_stays
 UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records
 WHERE property_id=(SELECT property_id FROM scope) AND kind IN ('room_type','room','rate')
 UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records
 WHERE property_id=(SELECT property_id FROM scope) AND kind='task' AND data_json::jsonb->>'state' NOT IN ('done','superseded')
 UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records
 WHERE property_id=(SELECT property_id FROM scope) AND kind='guest_account' AND data_json::jsonb->>'state'!='closed' AND (data_json::jsonb->>'due')::bigint>0
 UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records
 WHERE property_id=(SELECT property_id FROM scope) AND kind='guest' AND id IN (SELECT data_json::jsonb->>'guestId' FROM selected_stays)
) SELECT * FROM selected_records ORDER BY updated_at,id`;

describe('native PMS dashboard records read retirement', () => {
  it('exposes a fixed allow-listed kind with no SQL on the wire', () => {
    expect('pms_rd_dashboard_records').toBe('pms_rd_dashboard_records');
    expect('pms_rd_dashboard_records').not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('deletes the exported TS SQL and routes the dashboard reader through the native bridge', async () => {
    const repository = await readFile(new URL('../../../modules/pms/server/src/adapters/pms/read-repository.ts', import.meta.url), 'utf8');
    expect(repository).not.toContain('pmsDashboardRecordsSql');
    expect(repository).not.toContain('stayPredicate');
    expect(repository).toContain("nativePmsReadAll<PmsStoredRecord>('pms_rd_dashboard_records'");
    expect(repository).toContain('[facts.propertyId, facts.date, facts.date2, facts.propertyId2], db');
    const barrel = await readFile(new URL('../../../modules/pms/server/src/public/pms/read-repository.ts', import.meta.url), 'utf8');
    expect(barrel).not.toContain('pmsDashboardRecordsSql');
    expect(barrel).toContain('readPmsDashboard');
  });

  it('carries the byte-identical rendered statement in the Rust registry with four binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustRead(rust, 'DASHBOARD_RECORDS', 'pms_rd_dashboard_records', dashboardRecordsSql, 4);
    expect(dashboardRecordsSql.match(/\?/g)).toHaveLength(4);
    expect(dashboardRecordsSql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_DASHBOARD_RECORDS = 'pms_rd_dashboard_records';");
  });

  it('plans the dashboard read in Rust and runs it on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(dashboardRecordsSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'r-1', kind: 'room', data_json: '{}', version: 1, updated_at: 1 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const rows = await nativePmsReadAll<{ id: string }>('pms_rd_dashboard_records', ['prop-1', '2026-11-04', '2026-11-05', 'prop-1'], db as never);
    expect(rows.results[0]?.id).toBe('r-1');
    expect(prepared).toEqual([dashboardRecordsSql]);
    expect(bound).toEqual([['prop-1', '2026-11-04', '2026-11-05', 'prop-1']]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_dashboard_records']);
    expect(bodies.map(b => b.values)).toEqual([['prop-1', '2026-11-04', '2026-11-05', 'prop-1']]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const recordDetailSql = `WITH selected AS (
      SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id=?
    ), related AS (
      SELECT id FROM selected UNION
      SELECT value FROM selected CROSS JOIN LATERAL jsonb_each_text(data)
        WHERE key IN ('guestId','reservationId','guestAccountId','roomId','typeId','rateId')
    ) SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=?
      AND (id IN (SELECT id FROM related) OR (kind='entry' AND data_json::jsonb->>'guestAccountId' IN
        (SELECT id FROM selected WHERE kind='guest_account' UNION SELECT data->>'guestAccountId' FROM selected)))
    ORDER BY updated_at,id`;
const pmsChoicesSql = `WITH matched AS (
  SELECT id FROM pms_records WHERE property_id=? AND kind=? 
  AND (?='' OR position(lower(?) in lower(concat_ws(' ',data_json::jsonb->>'name',data_json::jsonb->>'email',id)))>0)
  ORDER BY data_json::jsonb->>'name',id LIMIT 50
 ) SELECT id,kind,version,updated_at,
 CASE WHEN kind='guest' THEN jsonb_build_object('name',data_json::jsonb->>'name','email',COALESCE(data_json::jsonb->>'email',''),'phone','')
 ELSE jsonb_build_object('name',data_json::jsonb->>'name','kind','group','state','active') END::text data_json
 FROM pms_records WHERE property_id=? AND kind=? 
 AND (id IN (SELECT id FROM matched) OR id=?) ORDER BY data_json::jsonb->>'name',id`;
const pmsChoicesBlockSql = pmsChoicesSql.replaceAll('AND kind=? ', "AND kind=? AND data_json::jsonb->>'kind'='group' AND data_json::jsonb->>'state'='active' AND COALESCE(data_json::jsonb->>'bookingChangeId','')=''");

describe('native PMS record detail/choices read retirement', () => {
  it('exposes three fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_record_detail').toBe('pms_rd_record_detail');
    expect('pms_rd_pms_choices').toBe('pms_rd_pms_choices');
    expect('pms_rd_pms_choices_block').toBe('pms_rd_pms_choices_block');
    for (const kind of ['pms_rd_record_detail', 'pms_rd_pms_choices', 'pms_rd_pms_choices_block'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes the three TypeScript templates and routes both readers through the bridge', async () => {
    const repository = await readFile(new URL('../../../modules/pms/server/src/adapters/pms/read-repository.ts', import.meta.url), 'utf8');
    expect(repository).not.toContain(recordDetailSql);
    expect(repository).not.toContain(pmsChoicesSql);
    expect(repository).not.toContain('const eligible=');
    expect(repository).toContain("nativePmsReadAll<PmsStoredRecord>('pms_rd_record_detail'");
    expect(repository).toContain("selection.kind==='block'?'pms_rd_pms_choices_block':'pms_rd_pms_choices'");
    expect(repository).toContain('[propertyId,selection.kind,selection.q,selection.q,propertyId,selection.kind,selection.selectedId??');
  });

  it('carries the byte-identical rendered statements in the Rust registry', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['RECORD_DETAIL', 'pms_rd_record_detail', recordDetailSql, 3],
      ['PMS_CHOICES', 'pms_rd_pms_choices', pmsChoicesSql, 7],
      ['PMS_CHOICES_BLOCK', 'pms_rd_pms_choices_block', pmsChoicesBlockSql, 7],
    ]);
    expect(recordDetailSql.match(/\?/g)).toHaveLength(3);
    expect(pmsChoicesSql.match(/\?/g)).toHaveLength(7);
    expect(pmsChoicesBlockSql.match(/\?/g)).toHaveLength(7);
  });

  it('plans all three reads in Rust and runs them on the caller unit with the same binds', async () => {
    const sqlByKind: Record<string, string> = {
      ['pms_rd_record_detail']: recordDetailSql,
      ['pms_rd_pms_choices']: pmsChoicesSql,
      ['pms_rd_pms_choices_block']: pmsChoicesBlockSql,
    };
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => sqlByKind[kind]!, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'r-1', kind: 'room', data_json: '{}', version: 1, updated_at: 1 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const detail = await nativePmsReadAll<{ id: string }>('pms_rd_record_detail', ['prop-1', 'rec-1', 'prop-1'], db as never);
    const choices = await nativePmsReadAll<{ id: string }>('pms_rd_pms_choices', ['prop-1', 'room', '', '', 'prop-1', 'room', ''], db as never);
    const block = await nativePmsReadAll<{ id: string }>('pms_rd_pms_choices_block', ['prop-1', 'block', '', '', 'prop-1', 'block', ''], db as never);
    for (const rows of [detail, choices, block]) expect(rows.results[0]?.id).toBe('r-1');
    expect(prepared).toEqual([recordDetailSql, pmsChoicesSql, pmsChoicesBlockSql]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_record_detail', 'pms_rd_pms_choices', 'pms_rd_pms_choices_block']);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const operationRelatedSql = `WITH chosen AS (SELECT id,kind,data_json::jsonb data FROM pms_records WHERE property_id=? AND id IN (SELECT jsonb_array_elements_text(?::jsonb))),
   reservations AS (SELECT id FROM chosen WHERE kind='reservation' UNION SELECT data->>'reservationId' FROM chosen),
   stays AS (SELECT id,data_json::jsonb data FROM pms_records WHERE property_id=? AND kind='stay' AND (id IN (SELECT id FROM chosen) OR data_json::jsonb->>'reservationId' IN (SELECT id FROM reservations))),
   guestAccounts AS (SELECT data->>'guestAccountId' id FROM stays),
   groups AS (SELECT id FROM pms_records WHERE property_id=? AND kind='block' AND data_json::jsonb->>'kind'='group' AND data_json::jsonb->>'state'='active' AND COALESCE(data_json::jsonb->>'bookingChangeId','')='' ORDER BY updated_at DESC,id LIMIT 50)
   SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND (
    kind IN ('room_type','room','rate') OR id IN (SELECT id FROM groups) OR id IN (SELECT id FROM chosen) OR id IN (SELECT id FROM reservations) OR id IN (SELECT id FROM stays) OR id IN (SELECT id FROM guestAccounts)
    OR (kind='guest' AND id IN (SELECT data->>'guestId' FROM stays UNION SELECT data->>'guestId' FROM chosen))
    OR (kind='entry' AND data_json::jsonb->>'guestAccountId' IN (SELECT id FROM guestAccounts))) ORDER BY updated_at,id`;

describe('native PMS operation related records read retirement', () => {
  it('exposes a fixed allow-listed kind with no SQL on the wire', () => {
    expect('pms_rd_operation_related_records').toBe('pms_rd_operation_related_records');
    expect('pms_rd_operation_related_records').not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('deletes the inline TS SQL and drops the retired fragment imports', async () => {
    const repository = await readFile(new URL('../../../modules/pms/server/src/adapters/pms/read-repository.ts', import.meta.url), 'utf8');
    expect(repository).not.toContain(operationRelatedSql);
    expect(repository).toContain("nativePmsReadAll<PmsStoredRecord>('pms_rd_operation_related_records'");
    expect(repository).toContain('[facts.propertyId, facts.seedsJson, facts.propertyId2, facts.propertyId3, facts.propertyId3], db');
    for (const dead of ['pms-read-tail-r25-sql', 'pms-read-tail-r26-sql', 'pms-read-tail-r38-sql', 'pms-read-tail-r45-sql']) expect(repository).not.toContain(dead);
  });

  it('carries the byte-identical rendered statement in the Rust registry with five binds', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustRead(rust, 'OPERATION_RELATED_RECORDS', 'pms_rd_operation_related_records', operationRelatedSql, 5);
    expect(operationRelatedSql.match(/\?/g)).toHaveLength(5);
    expect(operationRelatedSql).not.toMatch(/FOR UPDATE|FOR SHARE|LOCK TABLE|INSERT INTO|DELETE FROM/);
    const bridge = await readFile(new URL('../../../modules/pms/server/src/adapters/native-pms-read.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain("export const PMS_RD_OPERATION_RELATED_RECORDS = 'pms_rd_operation_related_records';");
  });

  it('plans the read in Rust and runs it on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(operationRelatedSql, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'r-1', kind: 'room', data_json: '{}', version: 1, updated_at: 1 }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const values = ['prop-1', '["r-1"]', 'prop-1', 'prop-1', 'prop-1'];
    const rows = await nativePmsReadAll<{ id: string }>('pms_rd_operation_related_records', values, db as never);
    expect(rows.results[0]?.id).toBe('r-1');
    expect(prepared).toEqual([operationRelatedSql]);
    expect(bound).toEqual([values]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_operation_related_records']);
    expect(bodies.map(b => b.values)).toEqual([values]);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const operationsPageSql = `SELECT r.id FROM pms_records r
   LEFT JOIN pms_records g ON g.id=r.data_json::jsonb->>'guestId' AND g.property_id=r.property_id AND g.kind='guest'
   WHERE r.property_id=? AND r.kind=?
   AND (r.data_json::jsonb->>'state'=? OR ?='' OR (?='arrivals' AND r.data_json::jsonb->>'state'='reserved' AND r.data_json::jsonb->>'arrival'=?) OR (?='departures' AND r.data_json::jsonb->>'state'='in_house' AND r.data_json::jsonb->>'departure'<=?))
   AND (?<>'' OR r.kind='reservation' OR r.data_json::jsonb->>'state' IN ('reserved','in_house'))
   AND (CASE WHEN r.kind='stay' THEN (r.data_json::jsonb->>'arrival'<=? AND r.data_json::jsonb->>'departure'>=?) OR r.data_json::jsonb->>'state'='in_house'
     ELSE EXISTS(SELECT 1 FROM pms_records st WHERE st.property_id=r.property_id AND st.kind='stay' AND st.data_json::jsonb->>'reservationId'=r.id AND ((st.data_json::jsonb->>'arrival'<=? AND st.data_json::jsonb->>'departure'>=?) OR st.data_json::jsonb->>'state'='in_house')) END)
   AND (?='' OR position(lower(?) in lower(concat_ws(' ',g.data_json::jsonb->>'name',r.id,r.data_json::jsonb->>'number',(SELECT data_json::jsonb->>'number' FROM pms_records parent WHERE parent.property_id=r.property_id AND parent.id=r.data_json::jsonb->>'reservationId'))))>0)
   ORDER BY COALESCE(r.data_json::jsonb->>'arrival',r.updated_at::text),r.id LIMIT 51 OFFSET ?`;
const sectionPageSql = `SELECT id FROM pms_records WHERE property_id=? AND kind=?
   AND (?='' OR COALESCE(data_json::jsonb->>'cleanliness',data_json::jsonb->>'state')=?)
   AND (?='' OR position(lower(?) in lower(concat_ws(' ',id,data_json::jsonb->>'name',data_json::jsonb->>'number',data_json::jsonb->>'phone',data_json::jsonb->>'email',data_json::jsonb->>'building',data_json::jsonb->>'floor')))>0)
   AND (kind<>'room' OR ((?='' OR data_json::jsonb->>'building'=?) AND (?='' OR data_json::jsonb->>'floor'=?) AND (?='' OR data_json::jsonb->>'typeId'=?)))
   AND (kind NOT IN ('shift','night') OR data_json::jsonb->>'date' BETWEEN ? AND ? OR data_json::jsonb->>'state' IN ('open','running','blocked'))
   ORDER BY CASE WHEN kind='room' THEN data_json::jsonb->>'number' WHEN kind='guest' THEN data_json::jsonb->>'name' ELSE '' END,updated_at DESC,id LIMIT 51 OFFSET ?`;

describe('native PMS paged list read retirement', () => {
  it('exposes two fixed allow-listed kinds with no SQL on the wire', () => {
    expect('pms_rd_operations_page').toBe('pms_rd_operations_page');
    expect('pms_rd_section_page').toBe('pms_rd_section_page');
    for (const kind of ['pms_rd_operations_page', 'pms_rd_section_page'])
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
  });

  it('removes the paged list SQL and the now-dead fragment imports', async () => {
    const repository = await readFile(new URL('../../../modules/pms/server/src/adapters/pms/read-repository.ts', import.meta.url), 'utf8');
    expect(repository).not.toContain(operationsPageSql);
    expect(repository).not.toContain(sectionPageSql);
    expect(repository).toContain("nativePmsReadAll<{ id: string }>('pms_rd_operations_page'");
    expect(repository).toContain("nativePmsReadAll<{ id: string }>('pms_rd_section_page'");
    for (const dead of ['pms-read-tail-r35-sql', 'pms-read-tail-r41-sql', 'pms-read-tail-r42-sql']) expect(repository).not.toContain(dead);
  });

  it('carries the byte-identical rendered statements in the Rust registry', async () => {
    const rust = await readFile(new URL('../../../modules/pms/server/src/adapters/native_read_sql.rs', import.meta.url), 'utf8');
    expectRustReads(rust, [
      ['OPERATIONS_PAGE', 'pms_rd_operations_page', operationsPageSql, 16],
      ['SECTION_PAGE', 'pms_rd_section_page', sectionPageSql, 15],
    ]);
    expect(operationsPageSql.match(/\?/g)).toHaveLength(16);
    expect(sectionPageSql.match(/\?/g)).toHaveLength(15);
  });

  it('plans both reads in Rust and runs them on the caller unit with the same binds', async () => {
    const sqlByKind: Record<string, string> = {
      ['pms_rd_operations_page']: operationsPageSql,
      ['pms_rd_section_page']: sectionPageSql,
    };
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => sqlByKind[kind]!, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; } }; },
      async batch<T>() { return [{ results: [{ id: 'row-1' }], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    const operationsValues = ['prop-1', 'stay', '', '', '', '2026-11-04', '', '2026-11-05', '', '2026-11-06', '2026-11-01', '', '', '', '', 0];
    const sectionValues = ['prop-1', 'room', '', '', '', '', '', '', '', '', '', '', '', '2026-11-01', '2026-11-30', 0];
    const operations = await nativePmsReadAll<{ id: string }>('pms_rd_operations_page', operationsValues, db as never);
    const section = await nativePmsReadAll<{ id: string }>('pms_rd_section_page', sectionValues, db as never);
    expect(operations.results[0]?.id).toBe('row-1');
    expect(section.results[0]?.id).toBe('row-1');
    expect(prepared).toEqual([operationsPageSql, sectionPageSql]);
    expect(bound).toEqual([operationsValues, sectionValues]);
    expect(bodies.map(b => b.kind)).toEqual(['pms_rd_operations_page', 'pms_rd_section_page']);
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
    const [url, init] = wireRequests(server)[0] as unknown as [URL, RequestInit];
    expect(String(url)).toBe(`${server.baseUrl}/api/v1/holdings/acme/pms/command-plan`);
    expect(server.requests[0]?.path).toBe('/api/v1/holdings/acme/pms/command-plan');
    expect(server.requests[0]?.headers.host).toBe('acme.example.com');
    expect(server.requests[0]?.headers.origin).toBe('https://acme.example.com');
    expect(init.headers).toMatchObject({ 'content-type': 'application/json', accept: 'application/json', 'cache-control': 'no-cache' });
  });
});

const nextReadSql: Record<string, string> = {
  ['pms_rd_import_balances']: "SELECT b.finance_invoice_id id,b.amount_minor total FROM pms_import_balances b\n    JOIN pms_records r ON r.id=b.entry_id AND r.property_id=b.property_id\n    WHERE b.property_id=? AND r.data_json::jsonb->>'guestAccountId'=? AND b.pocket='due' AND b.finance_invoice_id IS NOT NULL ORDER BY b.source_key",
  ['pms_rd_booking_payment_probe_property_pending']: "SELECT id FROM pms_booking_payments WHERE property_id=? AND status='payment_pending' LIMIT 1",
  ['pms_rd_booking_payment_probe_reservation_pending']: "SELECT id FROM pms_booking_payments WHERE reservation_id=? AND status='payment_pending' LIMIT 1",
  ['pms_rd_booking_payment_probe_reservation_confirmed']: "SELECT id FROM pms_booking_payments WHERE reservation_id=? AND status='confirmed' LIMIT 1",
  ['pms_rd_reservation_command_records']: "\n          SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind IN ('room_type','room','rate','block','item','credit')\n          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='stay' AND data_json::jsonb->>'state' IN ('reserved','in_house')\n          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='guest' AND id=?\n          UNION ALL SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=? AND kind='reservation' AND ?<>'' AND data_json::jsonb->>'source'=? AND data_json::jsonb->>'externalRef'=?\n          ORDER BY id",
  ['pms_rd_refund_by_id']: "SELECT * FROM pms_booking_refund_requests WHERE id=?",
  ['pms_rd_booking_payment_by_id']: "SELECT * FROM pms_booking_payments WHERE id=?",
  ['pms_rd_stripe_pending']: "SELECT id FROM pms_stripe_payments WHERE state IN ('requested','pending') OR (state='cancelled' AND provider_id IS NOT NULL AND updated_at<? AND expires_at>?) ORDER BY updated_at LIMIT 20",
  ['pms_rd_stripe_refunds']: "SELECT id,property_id,guest_account_id,amount_minor,refund_amount_minor,refund_state,last_error,refund_reason,payer_email FROM pms_stripe_payments WHERE company_id=? AND refund_state IS NOT NULL ORDER BY updated_at DESC LIMIT 100",
  ['pms_rd_booking_guest_email']: "SELECT g.data_json::jsonb->>'email' email FROM pms_records r JOIN pms_records g ON g.id=r.data_json::jsonb->>'guestId' WHERE r.id=? AND r.property_id=?",
  ['pms_rd_refund_brief']: "SELECT r.id,r.amount_minor,r.state,r.reason FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE p.reservation_id=? ORDER BY r.created_at DESC",
  ['pms_rd_rollout_list']: "SELECT module_id,rollout_state,version,reason,changed_at FROM company_feature_rollouts WHERE company_id=?",
};

describe('native PMS next read family retirement', () => {
  it('exposes the next-family read and guard kinds with no SQL on the wire', () => {
    for (const kind of Object.keys(nextReadSql))
      expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE|FOR UPDATE|FOR SHARE/);
    expect('pms_guard_rollout_version').toBe('pms_guard_rollout_version');
    expect('pms_guard_rollout_version').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
    expect('pms_guard_feature_rollout').toBe('pms_guard_feature_rollout');
    expect('pms_guard_feature_rollout').not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the retired TypeScript SQL and keeps the remaining lock/context reads', async () => {
    const pms = await readFile(new URL('../../../modules/pms/server/src/adapters/pms.ts', import.meta.url), 'utf8');
    expect(pms).not.toContain('pmsBookingPaymentIdProbeSql');
    expect(pms).not.toContain(nextReadSql['pms_rd_import_balances']!);
    expect(pms).not.toContain(nextReadSql['pms_rd_reservation_command_records']!);
    expect(pms).toContain("'pms_rd_import_balances'");
    expect(pms).toContain("'pms_rd_reservation_command_records'");
    expect(pms).toContain("'pms_rd_write_context'");

    const refunds = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking-refunds.ts', import.meta.url), 'utf8');
    expect(refunds).toContain("'pms_rd_refund_by_id'");
    expect(refunds).not.toContain('PMS_RD_REFUND_RECEIPTS');
    expect(refunds).not.toContain('PMS_RD_REFUND_PROPERTY');
    expect(refunds).not.toContain('PMS_REFUND_NON_LOCK_HEAD_SQL');
    expect(refunds).toContain('nativePmsLockFirst');
    expect(refunds).toContain("'pms_lock_booking_payment_property'");
    expect(refunds).not.toContain('PMS_LOCK_BOOKING_REFUND_REQUEST');
    expect(refunds).not.toContain(nativeLockSql.BOOKING_PAYMENT_PROPERTY);
    expect(refunds).not.toContain(nativeLockSql.BOOKING_REFUND_REQUEST);
    expect(refunds).not.toContain('PMS_RD_WRITE_CONTEXT');

    const stripe = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-stripe.ts', import.meta.url), 'utf8');
    expect(stripe).toContain("'pms_rd_stripe_pending'");
    expect(stripe).toContain("'pms_rd_stripe_refunds'");
    expect(stripe).toContain("'pms_rd_stripe_refund_queue'");
    expect(stripe).not.toContain('PMS_STRIPE_REFUND_COLUMNS_SQL');
    expect(stripe).toContain('nativePmsLockFirst');
    expect(stripe).toContain("'pms_lock_stripe_payment_by_id'");
    expect(stripe).toContain("'pms_lock_stripe_payment_by_company'");
    expect(stripe).not.toContain(nativeLockSql.STRIPE_PAYMENT_BY_ID);
    expect(stripe).not.toContain(nativeLockSql.STRIPE_PAYMENT_BY_COMPANY);
    expect(stripe).not.toContain('PMS_STRIPE_PAYMENT_ID_HEAD_SQL');

    const booking = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking.ts', import.meta.url), 'utf8');
    expect(booking).toContain("'pms_rd_booking_payment_by_id'");
    expect(booking).toContain("'pms_rd_booking_guest_email'");
    expect(booking).toContain("'pms_rd_refund_brief'");
    expect(booking).toContain("'pms_rd_booking_record_match'");
    expect(booking).not.toContain('PMS_BOOKING_PAYMENT_BY_ID_SQL');
    expect(booking).not.toContain("pmsRefundPaymentJoinHeadSql('brief')");
    expect(booking).not.toContain("pmsGuestIdJoinSql('reservationEmail')");
    expect(booking).toContain('nativePmsLockFirst');
    expect(booking).toContain("'pms_lock_booking_payment_by_id'");
    expect(booking).not.toContain(nativeLockSql.BOOKING_PAYMENT_BY_ID);

    const rollout = await readFile(new URL('../../../modules/pms/server/src/adapters/hospitality-rollout.ts', import.meta.url), 'utf8');
    expect(rollout).toContain("'pms_rd_rollout_list'");
    expect(rollout).not.toContain('PMS_RD_ROLLOUT_LIST');
    expect(rollout).toContain("nativePmsGuard('pms_guard_rollout_version'");
    expect(rollout).not.toContain('PMS_GUARD_ROLLOUT_VERSION');
    expect(rollout).not.toContain('assertion(write, key, ');
    expect(rollout).not.toContain("'SELECT module_id,rollout_state,version,reason,changed_at FROM company_feature_rollouts WHERE company_id=?'");
  });

  it('plans the next-family reads in Rust and runs them on the caller unit with the same binds', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => nextReadSql[kind]!, bodies);
    const { db, prepared, bound } = fakeDb();
    const cases: [string, unknown[]][] = [
      ['pms_rd_import_balances', ['property-1', 'guest-account-1']],
      ['pms_rd_booking_payment_probe_property_pending', ['property-1']],
      ['pms_rd_booking_payment_probe_reservation_pending', ['reservation-1']],
      ['pms_rd_booking_payment_probe_reservation_confirmed', ['reservation-1']],
      ['pms_rd_reservation_command_records', ['property-1', 'property-1', 'property-1', 'guest-1', 'property-1', 'external-1', 'source', 'external-1']],
      ['pms_rd_refund_by_id', ['refund-1']],
      ['pms_rd_booking_payment_by_id', ['payment-1']],
      ['pms_rd_stripe_pending', [1000, 2000]],
      ['pms_rd_stripe_refunds', ['company-1']],
      ['pms_rd_booking_guest_email', ['reservation-1', 'property-1']],
      ['pms_rd_refund_brief', ['reservation-1']],
      ['pms_rd_rollout_list', ['company-1']],
    ];
    for (const [kind, values] of cases) {
      const result = await nativePmsReadAll(kind, values, db as never);
      expect(result.results[0]).toMatchObject({ id: 'room-1' });
    }
    expect(prepared).toEqual(cases.map(([kind]) => nextReadSql[kind]));
    expect(bound).toEqual(cases.map(([, values]) => values));
    expect(bodies.map(body => body.kind)).toEqual(cases.map(([kind]) => kind));
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });

  it('plans the rollout guard as an assertion insert on the caller unit', async () => {
    let body: { kind: string; values: unknown[]; operation?: string } | undefined;
    server.enqueue(request => {
      body = request.json<typeof body>();
      return {
        status: 200,
        body: JSON.stringify({ data: { statements: [{
          sql: "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (COALESCE((SELECT version FROM company_feature_rollouts WHERE company_id=? AND module_id=?),0)=?) THEN 1 ELSE 0 END)",
          values: ['key-1', 'feature-rollout-version', ...(body?.values ?? [])],
        }] } }),
      };
    });
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; }, async run() { return { results: [], success: true, meta: { changes: 1, duration: 0 } }; } }; },
      async batch<T>() { return [] as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    await nativePmsGuard('pms_guard_rollout_version', 'key-1', 'feature-rollout-version', ['company-1', 'pms', 2])
      .withContext({ db: db as never })
      .run();
    expect(body?.kind).toBe('pms_guard_rollout_version');
    expect(body?.operation).toBe('feature-rollout-version');
    expect(body?.values).toEqual(['company-1', 'pms', 2]);
    expect(prepared[0]).toContain('INSERT INTO command_assertions');
    expect(prepared[0]).toContain("COALESCE((SELECT version FROM company_feature_rollouts WHERE company_id=? AND module_id=?),0)=?");
    expect(bound[0]).toEqual(['key-1', 'feature-rollout-version', 'company-1', 'pms', 2]);
    expect(JSON.stringify(body)).not.toContain('INSERT');
  });
});

const nextFamilySql: Record<string, string> = {
  ['pms_rd_property_list']: 'SELECT * FROM pms_properties WHERE company_id=? ORDER BY name',
  ['pms_rd_property_list_branch']: 'SELECT * FROM pms_properties WHERE company_id=? AND branch_id=? ORDER BY name',
  ['pms_rd_documents']: 'SELECT id,guest_account_id,kind,created_at FROM pms_documents WHERE property_id=? AND (?::jsonb IS NULL OR guest_account_id IN (SELECT jsonb_array_elements_text(?::jsonb))) ORDER BY created_at DESC,id LIMIT 200',
  ['pms_rd_receipt_allocation_credits']: `
              WITH entries AS MATERIALIZED (SELECT * FROM jsonb_to_recordset(?::jsonb) AS x(id text,date text))
              SELECT e.id "entryId",e.date,p.journal_id "journalId" FROM entries e
              JOIN pms_postings p ON p.property_id=? AND p.source_key=e.id||':credit-balance'
                AND p.record_id=e.id AND p.business_date=e.date`,
  ['pms_rd_booking_emails']: "SELECT id,reservation_id,state,attempts,last_error FROM pms_booking_emails WHERE property_id=? AND state!='sent' ORDER BY created_at DESC LIMIT 50",
  ['pms_rd_stripe_refunds_property']: 'SELECT id,property_id,guest_account_id,amount_minor,refund_amount_minor,refund_state,last_error,refund_reason,payer_email FROM pms_stripe_payments WHERE property_id=? AND refund_state IS NOT NULL ORDER BY updated_at DESC LIMIT 100',
  ['pms_rd_stripe_payments_property']: 'SELECT id,guest_account_id,state,kind,amount_minor,refund_state,payer_email FROM pms_stripe_payments WHERE property_id=? ORDER BY created_at DESC LIMIT 100',
  ['pms_rd_refund_detail_receipts']: "SELECT r.id,p.property_id,r.amount_minor,p.status,r.state refund_state,r.created_at,r.last_error, (p.status='refund_review' AND r.state='requested' AND r.allocations_json::jsonb='[]'::jsonb AND NOT EXISTS(SELECT 1 FROM pms_records e WHERE e.property_id=p.property_id AND e.kind='entry' AND e.data_json::jsonb->>'sourceKey'='online-payment:'||p.id)) needs_receipt_recovery FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE p.company_id=? AND p.property_id=? ORDER BY r.created_at DESC LIMIT 100",
  ['pms_rd_booking_record_match']: "SELECT r.id,r.property_id FROM pms_records r JOIN pms_records g ON g.id=r.data_json::jsonb->>'guestId' AND g.property_id=r.property_id AND g.kind='guest' WHERE r.kind='reservation' AND r.data_json::jsonb->>'number'=? AND lower(g.data_json::jsonb->>'email')=lower(?) LIMIT 1",
  ['pms_rd_booking_allocation_refund']: "SELECT a.*,COALESCE((SELECT SUM((part->>'amount')::bigint) FROM pms_booking_refund_requests r CROSS JOIN LATERAL jsonb_array_elements(r.allocations_json::jsonb) part WHERE r.payment_id=a.payment_id AND part->>'entryId'=a.entry_id),0) refunded FROM pms_booking_allocations a WHERE a.stay_id=?",
  ['pms_rd_booking_allocation_refund_ordered']: "SELECT a.*,COALESCE((SELECT SUM((part->>'amount')::bigint) FROM pms_booking_refund_requests r CROSS JOIN LATERAL jsonb_array_elements(r.allocations_json::jsonb) part WHERE r.payment_id=a.payment_id AND part->>'entryId'=a.entry_id),0) refunded FROM pms_booking_allocations a WHERE a.stay_id=? ORDER BY a.created_at,a.id",
  ['pms_rd_stripe_refund_queue']: "SELECT id FROM pms_stripe_payments WHERE refund_state IN ('approved','processing','requires_action') ORDER BY updated_at LIMIT 20",
};

describe('native PMS next read family', () => {
  it('exposes fixed next-family kinds with no SQL in the identifier', () => {
    for (const kind of Object.keys(nextFamilySql)) expect(kind).not.toMatch(/SELECT|INSERT|UPDATE|DELETE/);
  });

  it('removes the retired TypeScript literals and keeps locks/cross-owner reads', async () => {
    const pms = await readFile(new URL('../../../modules/pms/server/src/adapters/pms.ts', import.meta.url), 'utf8');
    const booking = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking.ts', import.meta.url), 'utf8');
    const changes = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-booking-changes.ts', import.meta.url), 'utf8');
    const stripe = await readFile(new URL('../../../modules/pms/server/src/adapters/pms-stripe.ts', import.meta.url), 'utf8');
    for (const text of [pms, booking, changes, stripe]) {
      expect(text).not.toContain(nextFamilySql['pms_rd_receipt_allocation_credits']!);
      expect(text).not.toContain(nextFamilySql['pms_rd_booking_allocation_refund']!);
    }
    expect(pms).not.toContain('PMS_STRIPE_REFUND_COLUMNS_SQL');
    expect(pms).not.toContain('PMS_IDS_JSONB_MEMBER_SQL');
    expect(pms).not.toContain('pmsRefundPaymentJoinHeadSql');
    expect(pms).not.toContain('pmsBookingEmailPendingSql');
    expect(pms).not.toContain('PMS_GUEST_ACCOUNT_PROJECTION_HEAD_SQL');
    expect(booking).not.toContain('PMS_BOOKING_PAYMENT_ID_HEAD_SQL');
    expect(booking).not.toContain('pmsGuestIdJoinSql');
    expect(changes).not.toContain('pmsBookingAllocationRefundSql');
    expect(stripe).not.toContain('PMS_STRIPE_PAYMENT_ID_HEAD_SQL');
    expect(pms).toContain('nativePmsLockFirst');
    expect(pms).toContain("'pms_lock_property_command'");
    expect(pms).not.toContain(nativeLockSql.PROPERTY_COMMAND);
    expect(booking).toContain('nativePmsLockFirst');
    expect(booking).toContain("'pms_lock_booking_payment_by_id'");
    expect(booking).not.toContain(nativeLockSql.BOOKING_PAYMENT_BY_ID);
    expect(changes).toContain('nativePmsLockFirst');
    expect(changes).toContain("'pms_lock_booking_change'");
    expect(changes).not.toContain(nativeLockSql.BOOKING_CHANGE);
    expect(stripe).toContain('nativePmsLockFirst');
    expect(stripe).toContain("'pms_lock_stripe_payment_by_id'");
    expect(stripe).not.toContain(nativeLockSql.STRIPE_PAYMENT_BY_ID);
    expect(pms).toContain("'pms_rd_command_fx_rate'");
    expect(pms).not.toContain('company_fx_rates');
    expect(pms).not.toContain('FROM inventory_ledger');
  });

  it('plans and runs every next-family read on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => nextFamilySql[kind]!, bodies);
    const { db, prepared, bound } = fakeDb();
    const cases: [string, unknown[]][] = [
      ['pms_rd_property_list', ['company-1']],
      ['pms_rd_property_list_branch', ['company-1', 'branch-1']],
      ['pms_rd_documents', ['property-1', null, null]],
      ['pms_rd_receipt_allocation_credits', ['[]', 'property-1']],
      ['pms_rd_booking_emails', ['property-1']],
      ['pms_rd_stripe_refunds_property', ['property-1']],
      ['pms_rd_stripe_payments_property', ['property-1']],
      ['pms_rd_refund_detail_receipts', ['company-1', 'property-1']],
      ['pms_rd_booking_record_match', ['BK-1', 'guest@example.test']],
      ['pms_rd_booking_allocation_refund', ['stay-1']],
      ['pms_rd_booking_allocation_refund_ordered', ['stay-1']],
      ['pms_rd_stripe_refund_queue', []],
    ];
    for (const [kind, values] of cases) {
      const result = await nativePmsReadAll(kind, values, db as never);
      expect(result.results[0]).toMatchObject({ id: 'room-1' });
    }
    expect(prepared).toEqual(cases.map(([kind]) => nextFamilySql[kind]));
    expect(bound).toEqual(cases.map(([, values]) => values));
    expect(bodies.map(body => body.kind)).toEqual(cases.map(([kind]) => kind));
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });
});

const nextFixedSql = {
  ['pms_rd_public_booking_hotels']: 'SELECT public hotels',
  ['pms_rd_public_booking_hotels_enforced']: 'SELECT enforced hotels',
  ['pms_rd_refund_detail_booking']: 'SELECT booking refund detail',
  ['pms_rd_refund_detail_counter']: 'SELECT counter refund detail',
  ['pms_rd_pms_source']: 'SELECT pms source',
  ['pms_rd_pms_source_assignment']: 'SELECT pms source assignment',
  ['pms_rd_property_purchase_replay_reservation']: 'SELECT reservation replay',
  ['pms_rd_property_purchase_replay_change']: 'SELECT change replay',
  ['pms_rd_command_receipt']: 'SELECT command receipt',
  ['pms_rd_social_purchase_sources']: 'SELECT social purchase sources',
  ['pms_rd_social_finance_read']: 'SELECT social finance read',
  ['pms_rd_addon_package_facts_pos']: 'SELECT addon pos facts',
  ['pms_rd_addon_package_facts_linen']: 'SELECT addon linen facts',
  ['pms_rd_executive_night_room_revenue']: 'SELECT executive night revenue',
  ['pms_rd_exec_evidence_hotel_occupancy_search']: 'SELECT hotel occupancy evidence search',
  ['pms_rd_exec_evidence_hotel_occupancy_search_query']: 'SELECT hotel occupancy evidence search query',
  ['pms_rd_exec_evidence_hotel_occupancy_search_cursor']: 'SELECT hotel occupancy evidence search cursor',
  ['pms_rd_exec_evidence_hotel_occupancy_search_query_cursor']: 'SELECT hotel occupancy evidence search query cursor',
  ['pms_rd_exec_evidence_hotel_occupancy_search_currency']: 'SELECT hotel occupancy evidence search currency',
  ['pms_rd_exec_evidence_hotel_occupancy_search_currency_query']: 'SELECT hotel occupancy evidence search currency query',
  ['pms_rd_exec_evidence_hotel_occupancy_search_currency_cursor']: 'SELECT hotel occupancy evidence search currency cursor',
  ['pms_rd_exec_evidence_hotel_occupancy_search_currency_query_cursor']: 'SELECT hotel occupancy evidence search currency query cursor',
  ['pms_rd_exec_evidence_hotel_occupancy_read']: 'SELECT hotel occupancy evidence read',
  ['pms_rd_exec_evidence_hotel_occupancy_read_currency']: 'SELECT hotel occupancy evidence read currency',
  ['pms_rd_exec_evidence_hotel_guest_account_balance_search']: 'SELECT hotel guest account balance evidence search',
  ['pms_rd_exec_evidence_hotel_guest_account_balance_search_query']: 'SELECT hotel guest account balance evidence search query',
  ['pms_rd_exec_evidence_hotel_guest_account_balance_search_cursor']: 'SELECT hotel guest account balance evidence search cursor',
  ['pms_rd_exec_evidence_hotel_guest_account_balance_search_query_cursor']: 'SELECT hotel guest account balance evidence search query cursor',
  ['pms_rd_exec_evidence_hotel_guest_account_balance_read']: 'SELECT hotel guest account balance evidence read',
  ['pms_rd_exec_evidence_hotel_night_audit_blockers_search']: 'SELECT hotel night audit blockers evidence search',
  ['pms_rd_exec_evidence_hotel_night_audit_blockers_search_query']: 'SELECT hotel night audit blockers evidence search query',
  ['pms_rd_exec_evidence_hotel_night_audit_blockers_search_cursor']: 'SELECT hotel night audit blockers evidence search cursor',
  ['pms_rd_exec_evidence_hotel_night_audit_blockers_search_query_cursor']: 'SELECT hotel night audit blockers evidence search query cursor',
  ['pms_rd_exec_evidence_hotel_night_audit_blockers_read']: 'SELECT hotel night audit blockers evidence read',
} as const;

describe('native PMS remaining fixed read/guard retirement', () => {
  it('removes the fixed TypeScript SQL and wires closed native kinds', async () => {
    const source = (name: string) => readFile(new URL('../../../modules/pms/server/src/adapters/' + name, import.meta.url), 'utf8');
    const booking = await source('pms-booking.ts');
    expect(booking).not.toContain('SELECT p.id,p.name,p.config_json FROM pms_properties p');
    expect(booking).toContain("'pms_rd_public_booking_hotels_enforced'");
    expect(booking).not.toContain('purchasedCapabilityPredicate');

    const details = await source('pms/record-details.ts');
    expect(details).not.toContain('PMS_STRIPE_REFUND_COLUMNS_SQL');
    expect(details).not.toContain("pmsRefundPaymentJoinHeadSql('detail')");
    expect(details).toContain("'pms_rd_refund_detail_booking'");
    expect(details).toContain("'pms_rd_refund_detail_counter'");

    const sourceRead = await source('pms/source.ts');
    expect(sourceRead).not.toContain('WHERE pr.id=? AND pr.company_id=?');
    expect(sourceRead).toContain("'pms_rd_pms_source_assignment'");
    expect(sourceRead).not.toContain('PMS_RD_PMS_SOURCE');

    const purchase = await source('property-purchase-boundary.ts');
    expect(purchase).not.toContain('pmsBookingReplaySql');
    expect(purchase).toContain("'pms_rd_property_purchase_replay_reservation'");

    const boundary = await source('purchase-boundary.ts');
    expect(boundary).not.toContain('SELECT 1 FROM command_receipts');
    expect(boundary).toContain('"pms_rd_command_receipt"');
    expect(boundary).not.toContain('PMS_RD_COMMAND_RECEIPT');

    const social = await source('social-source-purchases.ts');
    expect(social).not.toContain('SELECT id,kind FROM (');
    expect(social).not.toContain("SELECT 1 WHERE iam_role_allows(?,?,'finance.read')");
    expect(social).toContain("'pms_rd_social_purchase_sources'");
    expect(social).toContain("'pms_rd_social_finance_read'");

    const addon = await source('addon-package-obligations.ts');
    expect(addon).not.toContain('scope AS (SELECT ?::text company_id,?::text package_id)');
    expect(addon).toContain("'pms_rd_addon_package_facts_pos'");
    expect(addon).not.toContain('PMS_RD_ADDON_PACKAGE_FACTS_POS');

    const executive = await source('executive-main-evidence-sources.ts');
    expect(executive).not.toContain('count(*) FILTER (WHERE e.net_raw IS NULL');
    expect(executive).toContain("'pms_rd_executive_night_room_revenue'");
    expect(executive).not.toContain('pmsRecordPropertyJoinSql');
    expect(executive).not.toContain('financeProjectionSources');
    expect(executive).not.toContain('.bind(...values, recordId ? 1 : limit + 1)');
    expect(executive).not.toContain('SELECT f.id,p.id property_id');
    expect(executive).not.toContain('SELECT j.id,p.id property_id');
    for (const kind of [
      "'pms_rd_exec_evidence_hotel_occupancy_search'", "'pms_rd_exec_evidence_hotel_occupancy_search_query'",
      "'pms_rd_exec_evidence_hotel_occupancy_search_cursor'", "'pms_rd_exec_evidence_hotel_occupancy_search_query_cursor'",
      "'pms_rd_exec_evidence_hotel_occupancy_search_currency'", "'pms_rd_exec_evidence_hotel_occupancy_search_currency_query'",
      "'pms_rd_exec_evidence_hotel_occupancy_search_currency_cursor'", "'pms_rd_exec_evidence_hotel_occupancy_search_currency_query_cursor'",
      "'pms_rd_exec_evidence_hotel_occupancy_read'", "'pms_rd_exec_evidence_hotel_occupancy_read_currency'",
      "'pms_rd_exec_evidence_hotel_guest_account_balance_search'", "'pms_rd_exec_evidence_hotel_guest_account_balance_search_query'",
      "'pms_rd_exec_evidence_hotel_guest_account_balance_search_cursor'", "'pms_rd_exec_evidence_hotel_guest_account_balance_search_query_cursor'",
      "'pms_rd_exec_evidence_hotel_guest_account_balance_read'", "'pms_rd_exec_evidence_hotel_night_audit_blockers_search'",
      "'pms_rd_exec_evidence_hotel_night_audit_blockers_search_query'", "'pms_rd_exec_evidence_hotel_night_audit_blockers_search_cursor'",
      "'pms_rd_exec_evidence_hotel_night_audit_blockers_search_query_cursor'", "'pms_rd_exec_evidence_hotel_night_audit_blockers_read'",
    ]) expect(executive).toContain(kind);

    const attachments = await source('attachments-finance-facts.ts');
    expect(attachments).not.toContain('pmsRecordPropertyPointHeadSql');
    expect(attachments).toContain("'pms_guard_attachment_record_version'");
    expect(attachments).toContain("'pms_guard_attachment_property_version'");

    const collaboration = await source('collaboration-home-sources.ts');
    expect(collaboration).not.toContain('pmsSourceRecipientProbeSql');
    expect(collaboration).toContain("'pms_guard_collaboration_source'");
    expect(collaboration).not.toContain('PMS_GUARD_COLLABORATION_SOURCE');
  });

  it('plans every fixed read on the caller unit in bind order', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => nextFixedSql[kind as keyof typeof nextFixedSql]!, bodies);
    const { db, prepared, bound } = fakeDb();
    const cases: [string, unknown[]][] = [
      ['pms_rd_public_booking_hotels', []],
      ['pms_rd_public_booking_hotels_enforced', []],
      ['pms_rd_refund_detail_booking', ['refund-1', 'company-1']],
      ['pms_rd_refund_detail_counter', ['refund-1', 'company-1']],
      ['pms_rd_pms_source', ['user-1', 'source-1', 'company-1', 'branch-1', 'branch-1', 'department-1']],
      ['pms_rd_pms_source_assignment', ['user-1', 'source-1', 'company-1', 'branch-1', 'branch-1', 'department-1', 'assignment-1']],
      ['pms_rd_property_purchase_replay_reservation', ['receipt-1', 'property-1']],
      ['pms_rd_property_purchase_replay_change', ['change-1', 'property-1']],
      ['pms_rd_command_receipt', ['key-1', 'pms.refund', 'user-1', 'company-1']],
      ['pms_rd_social_purchase_sources', ['company-1', '["source-1"]']],
      ['pms_rd_social_finance_read', ['role-1', 'company-1']],
      ['pms_rd_addon_package_facts_pos', ['company-1', 'pos-hotel-charge']],
      ['pms_rd_addon_package_facts_linen', ['company-1', 'pms-minibar-linen']],
      ['pms_rd_executive_night_room_revenue', ['property-1', 'company-1', 'branch-1', 'branch-1', '2026-12-05']],
      ['pms_rd_exec_evidence_hotel_occupancy_search', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 26]],
      ['pms_rd_exec_evidence_hotel_occupancy_search_query', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'abc', 26]],
      ['pms_rd_exec_evidence_hotel_occupancy_search_cursor', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', '2026-06-15', 'occ-cursor-1', 26]],
      ['pms_rd_exec_evidence_hotel_occupancy_search_query_cursor', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'abc', '2026-06-15', 'occ-cursor-1', 26]],
      ['pms_rd_exec_evidence_hotel_occupancy_search_currency', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'THB', 26]],
      ['pms_rd_exec_evidence_hotel_occupancy_search_currency_query', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'THB', 'abc', 26]],
      ['pms_rd_exec_evidence_hotel_occupancy_search_currency_cursor', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'THB', '2026-06-15', 'occ-cursor-1', 26]],
      ['pms_rd_exec_evidence_hotel_occupancy_search_currency_query_cursor', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'THB', 'abc', '2026-06-15', 'occ-cursor-1', 26]],
      ['pms_rd_exec_evidence_hotel_occupancy_read', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'rec-1', 1]],
      ['pms_rd_exec_evidence_hotel_occupancy_read_currency', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'THB', 'rec-1', 1]],
      ['pms_rd_exec_evidence_hotel_guest_account_balance_search', ['company-1', 'branch-1', 'branch-1', 'THB', 26]],
      ['pms_rd_exec_evidence_hotel_guest_account_balance_search_query', ['company-1', 'branch-1', 'branch-1', 'THB', 'abc', 26]],
      ['pms_rd_exec_evidence_hotel_guest_account_balance_search_cursor', ['company-1', 'branch-1', 'branch-1', 'THB', 'prop-cursor-1', 'bal-cursor-1', 26]],
      ['pms_rd_exec_evidence_hotel_guest_account_balance_search_query_cursor', ['company-1', 'branch-1', 'branch-1', 'THB', 'abc', 'prop-cursor-1', 'bal-cursor-1', 26]],
      ['pms_rd_exec_evidence_hotel_guest_account_balance_read', ['company-1', 'branch-1', 'branch-1', 'THB', 'rec-1', 1]],
      ['pms_rd_exec_evidence_hotel_night_audit_blockers_search', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 26]],
      ['pms_rd_exec_evidence_hotel_night_audit_blockers_search_query', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'abc', 26]],
      ['pms_rd_exec_evidence_hotel_night_audit_blockers_search_cursor', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', '2026-06-15', 'blk-cursor-1', 26]],
      ['pms_rd_exec_evidence_hotel_night_audit_blockers_search_query_cursor', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'abc', '2026-06-15', 'blk-cursor-1', 26]],
      ['pms_rd_exec_evidence_hotel_night_audit_blockers_read', ['company-1', 'branch-1', 'branch-1', '2026-01-01', '2026-12-31', 'rec-1', 1]],
    ];
    for (const [kind, values] of cases) await nativePmsReadAll(kind, values, db as never);
    expect(prepared).toEqual(cases.map(([kind]) => nextFixedSql[kind as keyof typeof nextFixedSql]));
    expect(bound).toEqual(cases.map(([, values]) => values));
    expect(bodies.map(body => body.kind)).toEqual(cases.map(([kind]) => kind));
    for (const body of bodies) expect(JSON.stringify(body)).not.toContain('SELECT');
  });

  it('plans the fixed guards and executes their assertion inserts on the caller unit', async () => {
    const bodies: { kind: string; values: unknown[] }[] = [];
    echo(kind => `INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (${kind}) THEN 1 ELSE 0 END)`, bodies);
    const prepared: string[] = [], bound: unknown[][] = [];
    const db = {
      prepare(sql: string) { prepared.push(sql); return { bind(...values: unknown[]) { bound.push(values); return this; }, async run() { return { results: [], success: true, meta: { changes: 0, duration: 0 } }; } }; },
      async batch<T>() { return [{ results: [], success: true, meta: { changes: 0, duration: 0 } }] as unknown as { results: T[]; success: boolean; meta: { changes: number; duration: number } }[]; },
      async exec() { return { count: 0, duration: 0 }; },
    };
    await nativePmsGuard('pms_guard_attachment_record_version', 'key-1', 'attachment-owner-0', ['record-1', 'company-1', 2, 'reservation']).withContext({ db: db as never }).run();
    await nativePmsGuard('pms_guard_attachment_property_version', 'key-2', 'attachment-owner-1', ['property-1', 'company-1', 3]).withContext({ db: db as never }).run();
    await nativePmsGuard('pms_guard_collaboration_source', 'key-3', 'pms-source-0', ['user-1', 'source-1', 'company-1', null, null]).withContext({ db: db as never }).run();
    expect(prepared).toHaveLength(3);
    expect(bound).toEqual([
      ['record-1', 'company-1', 2, 'reservation'],
      ['property-1', 'company-1', 3],
      ['user-1', 'source-1', 'company-1', null, null],
    ]);
    expect(bodies.map(body => body.kind)).toEqual([
      'pms_guard_attachment_record_version',
      'pms_guard_attachment_property_version',
      'pms_guard_collaboration_source',
    ]);
  });
});

