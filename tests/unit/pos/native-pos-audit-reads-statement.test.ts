import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
vi.mock('server-only', () => ({}));
import {
  nativePosAuditChargeToRoomStatement,
} from '../../../modules/pos/server/src/adapters/native-pos-audit-reads';
import { posOwnerConfig, startNativeTransport, type NativeTransport } from '../../support/native-transport/server';

const previous = process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
let server: NativeTransport;

beforeEach(async () => {
  server = await startNativeTransport();
});
const rows = [{ actor_id: 'actor' }];

afterEach(async () => {
  await server.close();
  if (previous === undefined) delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
  else process.env.ERPX_NATIVE_POS_OWNER_CONFIG = previous;
});

function mockDb(seen: { sql?: string; values?: unknown[] }) {
  return {
    prepare: (sql: string) => ({
      bind: (...values: unknown[]) => {
        seen.sql = sql;
        seen.values = values;
        return {
          all: async () => ({ results: rows, success: true, meta: { changes: 0, duration: 0 } }),
          first: async () => rows[0],
        };
      },
    }),
  };
}

const cases = [
  {
    name: 'actor that charged a sale to the room',
    kind: 'pos_audit_actor_charge_to_room',
    sql: "SELECT actor_id FROM pos_audit WHERE operation='sale.charge_to_room' AND record_id=? ORDER BY created_at DESC LIMIT 1",
    facts: { id: 'rec_1' },
    values: ['rec_1'],
    bridge: nativePosAuditChargeToRoomStatement,
  },
] as const;

describe('native POS audit actor read bridge', () => {
  it.each(cases)('requests the $name from the native owner registry only', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    server.enqueueJson({ data: { sql: item.sql, values: item.values } });
    const seen: { sql?: string; values?: unknown[] } = {};
    const result = await (item.bridge as (db: never, facts: never) => Promise<unknown>)(
      mockDb(seen) as never, item.facts as never,
    );
    expect(result).toEqual(rows[0]);
    expect(server.requests).toHaveLength(1);
    const [request] = server.requests;
    expect(request!.url).toBe('/api/v1/companies/system/pos/owner-write');
    expect(request!.headers.host).toBe(new URL(server.baseUrl).host);
    expect(request!.method).toBe('POST');
    expect(request!.headers['x-erpx-context-company']).toBe('system');
    expect(request!.headers['idempotency-key']).toMatch(/^[0-9a-f-]{36}$/);
    expect(request!.json()).toEqual({ company: 'system', kind: item.kind, values: [...item.values] });
    expect(seen.sql).toBe(item.sql);
    expect(seen.values).toEqual([...item.values]);
    expect(seen.sql).toMatch(/^SELECT /);
    expect(seen.sql).not.toMatch(/FOR UPDATE|FOR SHARE|FOR NO KEY UPDATE|LOCK TABLE|pg_advisory|INSERT|UPDATE |DELETE|RETURNING|pms_sources|pms_properties/);
    expect(seen.sql!.match(/\?/g)?.length).toBe(item.values.length);
  });

  it.each(cases)('fails closed for $name when the native owner service is unconfigured', async (item) => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(
      (item.bridge as (db: never, facts: never) => Promise<unknown>)({} as never, item.facts as never),
    ).rejects.toMatchObject({ code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503 });
    expect(server.requests).toHaveLength(0);
  });

  it('keeps no retired audit actor SQL literal in the TS core adapter', () => {
    const core = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    for (const item of cases) expect(core).not.toContain(item.sql);
    for (const fn of ['nativePosAuditChargeToRoomStatement'])
      expect(core).toContain(fn);
  });

  it('keeps row locks, the day-report registry and the Stripe registry inline', () => {
    const core = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    expect(core).not.toContain('SELECT * FROM pos_sales WHERE id=? FOR UPDATE');
    expect(core).toContain('nativePosSaleByIdLockStatement');
    expect(core).not.toContain("SELECT * FROM pos_fulfillments WHERE id=? FOR UPDATE");
    expect(core).toContain("nativePosFulfillmentByIdLockStatement");
    const owner = readFileSync(new URL('../../../modules/pos/server/src/adapters/owner_writes.rs', import.meta.url), 'utf8');
    expect(owner).toContain('crate::adapters::day_report_reads::SETTLEMENTS');
    expect(owner).toContain('crate::adapters::stripe_reads::REFUND_ID_BY_PROVIDER');
    expect(owner).toContain('crate::adapters::audit_reads::AUDIT_ACTOR_CHARGE_TO_ROOM');
    expect(owner).toContain('crate::adapters::audit_reads::AUDIT_ACTOR_KITCHEN_START');
    const auditReads = readFileSync(new URL('../../../modules/pos/server/src/adapters/audit_reads.rs', import.meta.url), 'utf8');
    expect(auditReads).toContain('"pos_audit_actor_kitchen_start"');
    expect(auditReads).toContain("SELECT actor_id FROM pos_audit WHERE operation='kitchen.start' AND record_id=? ORDER BY created_at DESC LIMIT 1");
    const bridge = readFileSync(new URL('../../../modules/pos/server/src/adapters/native-pos-audit-reads.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('nativePosAuditKitchenStartStatement');
  });
});
