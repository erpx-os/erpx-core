import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
vi.mock('server-only', () => ({}));
import { nativeCommercialOwnerRead } from '../../../modules/commercial/server/src/adapters/native-owner-read';

describe('native Commercial owner-read client', () => {
  const envKeys = [
    'ERPX_NATIVE_COMMERCIAL_OWNER_READ_CONFIG',
    'ERPX_NATIVE_COMMERCIAL_CONFIG',
    'ERPX_NATIVE_BILLING_CONFIG',
    'ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG',
  ] as const;
  const originals = new Map(envKeys.map((key) => [key, process.env[key]]));
  const envKey = envKeys[0];
  const snapshotSql = 'SELECT "holding_id","month" FROM billing_usage_snapshots';
  beforeEach(() => {
    process.env[envKey] = JSON.stringify({
      privateBaseUrl: 'http://127.0.0.1:44991',
      host: 'acme.example.test',
      holdingSlug: 'acme',
      origin: 'https://acme.example.test',
      timeoutMs: 1000,
    });
  });
  afterEach(() => {
    for (const [key, value] of originals) {
      if (value === undefined) delete process.env[key];
      else process.env[key] = value;
    }
    vi.unstubAllGlobals();
  });

  it('returns the owner-planned SELECT for each closed usage/projection kind', async () => {
    const kinds: string[] = [];
    const paths: string[] = [];
    vi.stubGlobal('fetch', vi.fn(async (url: URL, init: RequestInit) => {
      paths.push(String(url));
      kinds.push((JSON.parse(String(init.body)) as { kind: string }).kind);
      return new Response(JSON.stringify({ data: { sql: snapshotSql } }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      });
    }));
    for (const kind of ['usage.snapshot', 'usage.meter', 'usage.seat', 'principal.events']) {
      expect(await nativeCommercialOwnerRead(kind)).toBe(snapshotSql);
    }
    expect(kinds).toEqual(['usage.snapshot', 'usage.meter', 'usage.seat', 'principal.events']);
    expect(paths.every((path) => path.includes('/commercial/owner-read'))).toBe(true);
  });

  it('routes the two package-grant caller-unit lock kinds through the same owner route', async () => {
    const kinds: string[] = [];
    const paths: string[] = [];
    const lockSql = 'SELECT pg_advisory_xact_lock(hashtextextended(?,0))';
    vi.stubGlobal('fetch', vi.fn(async (url: URL, init: RequestInit) => {
      paths.push(String(url));
      kinds.push((JSON.parse(String(init.body)) as { kind: string }).kind);
      return new Response(JSON.stringify({ data: { sql: lockSql } }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      });
    }));
    for (const kind of ['package-grants.package-key', 'package-grants.revision-anchor'])
      expect(await nativeCommercialOwnerRead(kind)).toBe(lockSql);
    expect(kinds).toEqual(['package-grants.package-key', 'package-grants.revision-anchor']);
    expect(paths.every((path) => path.includes('/commercial/owner-read'))).toBe(true);

    const src = (rel: string) => readFileSync(resolve(__dirname, `../../../modules/commercial/server/src/${rel}`), 'utf8');
    const owner = src('domain/owner_read.rs');
    expect(owner).toContain('SELECT pg_advisory_xact_lock(hashtextextended(?,0))');
    expect(owner).toContain('SELECT version FROM company_package_revisions WHERE company_id=? FOR UPDATE');
    const caller = src('adapters/package-grants.ts');
    expect(caller).toContain("nativeCommercialOwnerRead('package-grants.package-key')");
    expect(caller).toContain("nativeCommercialOwnerRead('package-grants.revision-anchor')");
    expect(caller).toContain("executeNativeRun(database, { sql: await nativeCommercialOwnerRead('package-grants.package-key'), values: [`commercial.package:${key}`] })");
    expect(caller).toContain("executeNativeFirst(database, { sql: await nativeCommercialOwnerRead('package-grants.revision-anchor'), values: [companyId] })");
  });

  it('moves every projection read shell into the native owner contract', () => {
    const projection = readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters/projection.ts'), 'utf8');
    for (const kind of [
      'projection.principal-coverage',
      'projection.snapshot-header-lock',
      'projection.history-months',
    ]) expect(projection).toContain(kind);
    expect(projection).toContain('projection.principal-events-eval');
    expect(projection).not.toContain('plans.fragments.principalEvents');
    expect(projection).not.toMatch(/SELECT\s/);
  });

  it('advertises every retired read kind on the one owner-read route', async () => {
    const kinds: string[] = [];
    vi.stubGlobal('fetch', vi.fn(async (_url: URL, init: RequestInit) => {
      kinds.push((JSON.parse(String(init.body)) as { kind: string }).kind);
      return new Response(JSON.stringify({ data: { sql: snapshotSql } }), {
        status: 200,
        headers: { 'content-type': 'application/json' },
      });
    }));
    const ownerRs = readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/domain/owner_read.rs'), 'utf8');
    expect(ownerRs).toContain('pub const GRANT_HISTORY: &str = "package-grants.history-rights";');
    expect(readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters/native-owner-read.ts'), 'utf8')).not.toContain('export const COMMERCIAL_RD_GRANT_HISTORY');
    expect(readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters/native-owner-read.ts'), 'utf8')).not.toContain('export const COMMERCIAL_RD_SEAT_SNAPSHOT');
    expect(readFileSync(resolve(__dirname, '../../../modules/commercial/server/src/adapters/native-owner-read.ts'), 'utf8')).not.toContain('export const COMMERCIAL_RD_SEAT_SUMMARY_ROWS');
    for (const kind of [
      'package-grants.current-grant',
      'package-grants.grant-receipt',
      'package-grants.change-set-exists',
      'package-grants.change-set-receipt',
      'package-grants.company-grants',
      'package-grants.company-grants-for-share',
      'projection.principal-coverage',
      'projection.snapshot-header-lock',
      'projection.history-months',
    ]) expect(await nativeCommercialOwnerRead(kind)).toBe(snapshotSql);
    expect(kinds).toEqual([
      'package-grants.current-grant',
      'package-grants.grant-receipt',
      'package-grants.change-set-exists',
      'package-grants.change-set-receipt',
      'package-grants.company-grants',
      'package-grants.company-grants-for-share',
      'projection.principal-coverage',
      'projection.snapshot-header-lock',
      'projection.history-months',
    ]);
  });

  it('fails closed when configuration is missing', async () => {
    delete process.env[envKey];
    for (const key of ['ERPX_NATIVE_COMMERCIAL_CONFIG', 'ERPX_NATIVE_BILLING_CONFIG', 'ERPX_NATIVE_COMMERCIAL_OWNER_WRITE_CONFIG']) delete process.env[key];
    vi.stubGlobal('fetch', vi.fn(async () => { throw new Error('must not fetch'); }));
    await expect(nativeCommercialOwnerRead('usage.meter'))
      .rejects.toMatchObject({ code: 'COMMERCIAL_OWNER_READ_UNAVAILABLE', status: 503 });
  });

  it('fails closed on a non-SELECT or unavailable owner response', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('down', { status: 503 })));
    await expect(nativeCommercialOwnerRead('usage.snapshot'))
      .rejects.toMatchObject({ status: 503 });
    vi.stubGlobal('fetch', vi.fn(async () => new Response(JSON.stringify({ data: { sql: 'DELETE FROM billing_usage_meters' } }), {
      status: 200,
      headers: { 'content-type': 'application/json' },
    })));
    await expect(nativeCommercialOwnerRead('usage.seat'))
      .rejects.toMatchObject({ code: 'COMMERCIAL_OWNER_READ_RESPONSE_INVALID' });
  });
});
