import { afterEach, describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
// The settlement transport helpers are module-private (lane 208); the client
// is exercised through the live benefitSettlementEvents entry point.
import { benefitSettlementEvents } from '../../../modules/benefits/server/src/adapters/native-lane-settlement/client';

const ENV = 'ERPX_NATIVE_BENEFITS_SETTLEMENT_CONFIG';
const srcRoot = resolve(__dirname, '../../../modules/benefits/server/src');
const read = (name: string) => readFileSync(resolve(srcRoot, name), 'utf8');
const sql = read('adapters/native_settlement_events/postgres.rs');
const source = sql.match(/pub const SOURCE_SQL: &str = "([^"]+)"/)?.[1] ?? '';

let server: Server | undefined;
let responder: () => unknown = () => ({ events: [{ kind: 'plan', image: '{}' }] });
const captured: Array<{ url: string; headers: Record<string, string | string[] | undefined> }> = [];

async function listen(): Promise<number> {
  captured.length = 0;
  server = createServer((req, res) => {
    captured.push({ url: req.url ?? '', headers: req.headers });
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify(responder()));
  });
  await new Promise<void>(resolveListen => server!.listen(0, '127.0.0.1', resolveListen));
  const address = server.address();
  if (!address || typeof address === 'string') throw new Error('no listener');
  return address.port;
}
const configFor = (port: number) => JSON.stringify({
  privateBaseUrl: `http://127.0.0.1:${port}`,
  host: 'acme.example.com',
  holdingSlug: 'acme',
  origin: 'https://acme.example.com',
  timeoutMs: 1000,
});

afterEach(async () => {
  delete process.env[ENV];
  if (server) {
    server.closeAllConnections?.();
    await new Promise<void>(resolveClose => server!.close(() => resolveClose()));
    server = undefined;
  }
  responder = () => ({ events: [{ kind: 'plan', image: '{}' }] });
});

// The four-arm event history retired from package-obligations.ts, rendered with
// sqlx positional binds. Table order, projections and ORDER BY are unchanged.
const nativeOracle = "SELECT 'plan' kind,to_jsonb(event)::text image FROM benefit_plan_events event JOIN benefit_plans r ON r.id=event.plan_id WHERE r.company_id=$1 UNION ALL SELECT 'window',to_jsonb(event)::text FROM benefit_window_events event JOIN benefit_enrollment_windows r ON r.id=event.window_id WHERE r.company_id=$1 UNION ALL SELECT 'dependent',to_jsonb(event)::text FROM benefit_dependent_events event JOIN benefit_dependents r ON r.id=event.dependent_id WHERE r.company_id=$1 UNION ALL SELECT 'election',to_jsonb(event)::text FROM benefit_election_events event JOIN benefit_elections r ON r.id=event.election_id WHERE r.company_id=$1 ORDER BY kind,image";

describe('Benefits settlement event-history native route cutover', () => {
  test('the native sqlx statement keeps all four arms and the Company scope', () => {
    expect(source).toBe(nativeOracle);
    expect(source).not.toContain('?');
  });

  test('the TypeScript settlement adapter has no SQL and calls the native route only', () => {
    const adapter = read('adapters/package-obligations.ts');
    expect(adapter).not.toContain('benefitEventHistoryArm');
    expect(adapter).not.toContain('FROM benefit_plan_events');
    expect(adapter).not.toContain('FROM benefit_election_events');
    expect(adapter).toContain('benefitSettlementEvents(input.companyId)');
    const client = read('adapters/native-lane-settlement/client.ts');
    expect(client).not.toMatch(/\bSELECT\b|\bINSERT\b|\bUPDATE\b|\bDELETE\b/);
    expect(client).toContain('/benefits/settlement-events');
    for (const name of [
      'export const NATIVE_BENEFITS_SETTLEMENT_CONFIG',
      'export type Config',
      'export type SettlementEvent',
      'export function settlementConfiguration',
      'export function readSettlementEventsReply',
      'export function createSettlementEventsClient',
      'benefitPackageSettlementSources',
    ]) {
      expect(client).not.toContain(name);
    }
    expect(client).toContain('export async function benefitSettlementEvents');
    const domain = read('adapters/native_settlement_events/domain.rs');
    expect(domain).toContain('pub struct SettlementEventsRequest');
    expect(domain).toContain('pub struct SettlementEventFact');
  });

  test('the client validates replies and fails closed on invalid configuration', async () => {
    const port = await listen();
    process.env[ENV] = configFor(port);
    await expect(benefitSettlementEvents('company-1'))
      .resolves.toEqual({ results: [{ kind: 'plan', image: '{}' }] });
    responder = () => ({ events: [{ kind: 'plan', image: 1 }] });
    await expect(benefitSettlementEvents('company-1')).rejects.toMatchObject({ status: 503 });
    delete process.env[ENV];
    await expect(benefitSettlementEvents('company-1')).rejects.toMatchObject({ status: 503 });
  });

  test('the client sends one bounded Company header and no SQL', async () => {
    const port = await listen();
    process.env[ENV] = configFor(port);
    await expect(benefitSettlementEvents('company-1'))
      .resolves.toEqual({ results: [{ kind: 'plan', image: '{}' }] });
    expect(captured).toHaveLength(1);
    expect(captured[0].url).toBe('/api/v1/holdings/acme/benefits/settlement-events');
    expect(captured[0].headers['x-erpx-context-company']).toBe('company-1');
    await expect(benefitSettlementEvents('bad company')).rejects.toThrow();
  });
});

describe('Benefits read-tail r13 retirement check', () => {
  test('retirement:ts-statements stays strictly below the r13 BEFORE=57 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT/g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBeLessThan(57);
  });
});
