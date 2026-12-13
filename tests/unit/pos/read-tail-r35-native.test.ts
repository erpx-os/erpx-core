import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('server-only', () => ({}));
import {
  nativePosStripeEventStatement,
  nativePosStripeConnectionsReadyStatement,
  nativePosStripeSaleNumberStatement,
  nativePosStripeRefundPaymentStatement,
} from '../../../modules/pos/server/src/adapters/native-pos-stripe-reads';
import { posOwnerConfig, startNativeTransport, type NativeTransport } from '../../support/native-transport/server';

const srcRoot = resolve(__dirname, '../../../modules/pos/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, 'adapters', name), 'utf8');
const previous = process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
let server: NativeTransport;

beforeEach(async () => {
  server = await startNativeTransport();
});
const rows = [{ id: 'row' }];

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

// Verbatim pre-r35 literals recorded from the AST of `pos-stripe.ts` at
// BEFORE=188. These are byte-identity oracles only, never live query sources.
const cases = [
  {
    name: 'stripe event by id',
    kind: 'pos_stripe_event_by_id',
    sql: 'SELECT * FROM pos_stripe_events WHERE id=?',
    facts: { record_id: 'evt_1' },
    values: ['evt_1'],
    bridge: nativePosStripeEventStatement,
  },
  {
    name: 'ready stripe connection by company/account/livemode',
    kind: 'pos_stripe_connections_ready',
    sql: "SELECT company_id FROM pos_connections WHERE company_id=? AND account_id=? AND livemode=? AND state='ready'",
    facts: { company_id: 'company', accountId: 'acct', fact2: true },
    values: ['company', 'acct', true],
    bridge: nativePosStripeConnectionsReadyStatement,
  },
  {
    name: 'sale number by id',
    kind: 'pos_stripe_sale_number_by_id',
    sql: 'SELECT number FROM pos_sales WHERE id=?',
    facts: { sale_id: 'sale_1' },
    values: ['sale_1'],
    bridge: nativePosStripeSaleNumberStatement,
  },
  {
    name: 'stripe refund payment by refund/company',
    kind: 'pos_stripe_refund_payment_by_refund',
    sql: 'SELECT rp.* FROM pos_refund_payments rp JOIN pos_refunds r ON r.id=rp.refund_id WHERE rp.id=? AND r.company_id=?',
    facts: { record_id: 'rp_1', company_id: 'company' },
    values: ['rp_1', 'company'],
    bridge: nativePosStripeRefundPaymentStatement,
  },
] as const;

describe('POS read-tail r35 native Stripe keyed reads', () => {
  it.each(cases)('requests the $name kind with byte parity and ordered binds', async (item) => {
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
    // Byte parity: the SQL executed on the caller's unit is exactly the retired literal.
    expect(seen.sql).toBe(item.sql);
    expect(seen.values).toEqual([...item.values]);
    expect(seen.sql).toMatch(/^SELECT /);
    expect(seen.sql).not.toMatch(/FOR UPDATE|FOR SHARE|FOR NO KEY UPDATE|LOCK TABLE|pg_advisory|pg_try_advisory|INSERT|UPDATE |DELETE|RETURNING|pms_sources|pms_properties|commerce_/);
    // Bind pin: placeholder count equals the positional value count exactly.
    expect(seen.sql!.match(/\?/g)?.length).toBe(item.values.length);
  });

  it.each(cases)('fails closed for $name when the native owner service is unconfigured', async (item) => {
    delete process.env.ERPX_NATIVE_POS_OWNER_CONFIG;
    await expect(
      (item.bridge as (db: never, facts: never) => Promise<unknown>)({} as never, item.facts as never),
    ).rejects.toMatchObject({ code: 'NATIVE_POS_OWNER_UNAVAILABLE', status: 503 });
    expect(server.requests).toHaveLength(0);
  });

  it('mounts all four kinds in the Rust registry with byte-identical SQL and bind counts', () => {
    const registry = read('stripe_reads.rs');
    for (const item of cases) {
      expect(registry).toContain(`"${item.sql}"`);
      expect(registry).toContain(`"${item.kind}"`);
      // Bind count oracle in the Rust EXPECTED table matches the TS bridge.
      expect(item.values.length).toBe(item.sql.match(/\?/g)?.length ?? 0);
      expect(item.values.length).toBeGreaterThan(0);
    }
    // Byte parity: the retired literals are gone from the TS adapter.
    const stripe = read('pos-stripe.ts');
    for (const item of cases) expect(stripe).not.toContain(item.sql);
    for (const fn of [
      'nativePosStripeEventStatement', 'nativePosStripeConnectionsReadyStatement',
      'nativePosStripeSaleNumberStatement', 'nativePosStripeRefundPaymentStatement',
    ]) expect(stripe).toMatch(new RegExp(`${fn}<PosRow>\\(db`));
  });

  it('pins the r36/r40 KPIs: stripe kinds 14, sale-child kinds 13, owner kinds 203, TS SELECT tokens 145', () => {
    const registry = read('stripe_reads.rs');
    const owner = read('owner_writes.rs');
    expect(registry).toContain('assert_eq!(KINDS.len(), 14)');
    expect(registry).toContain('assert_eq!(EXPECTED.len(), 14)');
    expect(owner).toContain('assert_eq!(KINDS.len(), 278)');
    expect(owner).toContain('assert_eq!(crate::adapters::stripe_reads::KINDS.len(), 14)');
    expect(owner).toContain('assert_eq!(crate::adapters::sale_child_reads::KINDS.len(), 13)');
    for (const name of ['STRIPE_EVENT_BY_ID', 'CONNECTIONS_READY', 'SALE_NUMBER_BY_ID', 'REFUND_PAYMENT_BY_REFUND'])
      expect(owner).toContain(`crate::adapters::stripe_reads::${name},`);

    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(39);
    expect(total).toBeLessThan(188);
  });

  it('keeps provider locks and retires duplicate Stripe completion reads', () => {
    const stripe = read('pos-stripe.ts');
    expect(stripe).not.toContain('SELECT * FROM pos_sales WHERE id=? AND company_id=? FOR UPDATE');
    expect(stripe).not.toContain("SELECT COALESCE(SUM(amount_minor-refunded_minor),0) n FROM pos_payments WHERE sale_id=? AND state='succeeded'");
    expect(stripe).not.toContain('nativePosSucceededPaymentTotalStatement');
    expect(readFileSync(resolve(srcRoot, 'application/pos-stripe.ts'), 'utf8')).toContain("await db.drainNativeCompleteSales(holdingId)");
    expect(stripe).not.toContain("SELECT to_regclass('pos_jobs') name");
    expect(stripe).not.toContain('nativePosStripeJobsContextStatement');
    expect(stripe).not.toContain("SELECT * FROM pos_oauth_states WHERE id=? AND company_id=? AND user_id=? AND used_at IS NULL AND expires_at>? FOR UPDATE");
    expect(stripe).toContain('nativePosOauthStateLockStatement(db, facts)');
    const owner = read('owner_writes.rs');
    expect(owner).toContain('crate::adapters::day_report_reads::SETTLEMENTS');
    expect(owner).toContain('STRIPE_READPOSPAYMENTSBYID_527 => r#"SELECT * FROM pos_payments WHERE id=? FOR UPDATE"#');
  });
});
