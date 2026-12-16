import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
vi.mock('server-only', () => ({}));
import {
  nativePosChildTailLinesSumStatement,
  nativePosChildTailRefundPaymentStatement,
} from '../../../modules/pos/server/src/adapters/native-pos-child-tail';
import { posOwnerConfig, startNativeTransport, type NativeTransport } from '../../support/native-transport/server';

const previous = process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
let server: NativeTransport;

beforeEach(async () => {
  server = await startNativeTransport();
});
const rows = [{ id: 'row' }];
const facts = { fulfillment_id: 'ful-1', id: 'line-1', user: 'user-1' };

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
        return { first: async () => rows[0] };
      },
    }),
  };
}

const cases = [
  {
    name: 'fulfillment line quantity sum',
    kind: 'pos_child_tail_lines_sum',
    sql: 'SELECT COALESCE(SUM(quantity_milli),0) n FROM pos_lines WHERE fulfillment_id=? AND id<?',
    values: [facts.fulfillment_id, facts.id],
    bridge: nativePosChildTailLinesSumStatement,
  },
  {
    name: 'unsettled refund payment for a sale',
    kind: 'pos_child_tail_refund_payment',
    sql: "SELECT rp.id FROM pos_refund_payments rp JOIN pos_payments p ON p.id=rp.payment_id WHERE p.sale_id=? AND rp.state<>'succeeded'",
    values: ['sale-1'],
    bridge: nativePosChildTailRefundPaymentStatement,
  },
] as const;

type Bridge = (db: never, arg: never) => Promise<unknown>;
const invoke = (item: (typeof cases)[number], db: unknown) =>
  (item.bridge as Bridge)(
    db as never,
    (item.kind === 'pos_child_tail_refund_payment' ? 'sale-1' : facts) as never,
  );

describe('native POS child-tail read bridge (round 30)', () => {
  it.each(cases)('requests the $name from the native owner registry only', async (item) => {
    process.env.ERPX_NATIVE_POS_OWNER_CONFIG = posOwnerConfig(server);
    server.enqueueJson({ data: { sql: item.sql, values: [...item.values] } });
    const seen: { sql?: string; values?: unknown[] } = {};
    expect(await invoke(item, mockDb(seen))).toEqual(rows[0]);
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
    expect(seen.sql!.match(/\?/g)).toHaveLength(item.values.length);
    expect(seen.sql).not.toMatch(/FOR UPDATE|FOR SHARE|FOR NO KEY UPDATE|LOCK TABLE|pg_advisory|INSERT|UPDATE |DELETE|RETURNING|pms_sources|pms_properties|pos_day_closes|pos_stripe_routes/);
  });

  it.each(cases)('fails closed for $name when the native owner service is unconfigured', async (item) => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(invoke(item, {})).rejects.toMatchObject({ code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503 });
    expect(server.requests).toHaveLength(0);
  });

  it('keeps no retired child-tail SQL literal in the TS adapters', () => {
    const core = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    for (const item of cases) expect(core).not.toContain(item.sql);
    expect(core.match(/nativePosChildTail(LinesSum|RefundPayment)Statement\(db/g)).toHaveLength(2);
  });

  it('keeps the retired child-tail kinds only in the Rust registry', () => {
    const registry = readFileSync(new URL('../../../modules/pos/server/src/adapters/child_tail_reads.rs', import.meta.url), 'utf8');
    expect(registry).toContain('"pos_child_tail_created_by"');
    expect(registry).toContain('SELECT s.created_by FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id WHERE l.fulfillment_id=? AND s.created_by=? LIMIT 1');
    expect(registry).toContain('"pos_child_tail_completed_line"');
    expect(registry).toContain("SELECT l.id FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id WHERE l.fulfillment_id=? AND s.state='completed' AND l.returned_milli<l.quantity_milli");
    const bridge = readFileSync(new URL('../../../modules/pos/server/src/adapters/native-pos-child-tail.ts', import.meta.url), 'utf8');
    expect(bridge).not.toContain('nativePosChildTailCreatedByStatement');
    expect(bridge).not.toContain('nativePosChildTailCompletedLineStatement');
  });

  it('keeps row locks, PMS fragments and day-report/Stripe registries inline', () => {
    const core = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos-core.ts', import.meta.url), 'utf8');
    const pos = readFileSync(new URL('../../../modules/pos/server/src/adapters/pos.ts', import.meta.url), 'utf8');
    const dayReport = readFileSync(new URL('../../../modules/pos/server/src/adapters/native-pos-day-report.ts', import.meta.url), 'utf8');
    const stripe = readFileSync(new URL('../../../modules/pos/server/src/adapters/native-pos-stripe-reads.ts', import.meta.url), 'utf8');
    expect(core).not.toContain('SELECT * FROM pos_sales WHERE id=? FOR UPDATE');
    expect(core).toContain('nativePosSaleByIdLockStatement');
    expect(core).toContain("nativePosRun(db, facts.companyId, 'core_writecontext1_559', [facts.companyId])");
    expect(core).not.toContain('FOR UPDATE OF rp,r');
    expect(pos).not.toContain('${pmsProjectionSources.pms_sources}');
    expect(pos).toContain('nativePosPmsSourceReversalStatement(db, facts)');
    expect(core).not.toContain('${pmsProjectionSources.pms_properties}');
    expect(core).toContain('nativePosPmsPropertyStatement(db, facts)');
    expect(dayReport).toContain("'pos_day_report_");
    expect(stripe).toContain("'pos_stripe_");
  });
});
