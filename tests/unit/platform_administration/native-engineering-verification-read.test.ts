import { describe, expect, test, vi } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { resolve } from 'node:path';

vi.mock('server-only', () => ({}));

import {
  nativeEngineeringActiveRead,
  nativeEngineeringPriorRead,
} from '../../../modules/platform-administration/server/src/adapters/native-engineering-verification-read/client';

const srcRoot = resolve(__dirname, '../../../modules/platform-administration/server/src');
const source = (relative: string) => readFileSync(resolve(srcRoot, relative), 'utf8');
const validRaw = JSON.stringify({
  privateBaseUrl: 'http://127.0.0.1:4099',
  holdingSlug: 'acme',
  holdingId: 'H001',
  origin: 'http://127.0.0.1:3104',
  timeoutMs: 1000,
});
const validActiveQuery = {
  run: 'abcdef123456',
  sourceFingerprint: 'a'.repeat(64),
  softwareVersion: `release-${'a'.repeat(64)}`,
  fileManifestSha256: 'b'.repeat(64),
};

describe('Platform Administration native engineering read binding', () => {
  test('registered target configuration is parsed strictly and fails closed', async () => {
    const client = source('adapters/native-engineering-verification-read/client.ts');
    expect(client).toContain('function parseNativeEngineeringReadConfig');
    expect(client).not.toContain('export function parseNativeEngineeringReadConfig');
    expect(client).not.toContain('nativeEngineeringReadAvailable');
    for (const raw of [
      undefined,
      '',
      '{',
      validRaw.replace('4099', '3100'),
      validRaw.replace('4099', '8080'),
      validRaw.replace('"timeoutMs":1000', '"timeoutMs":100'),
      validRaw.replace('"holdingSlug":"acme"', '"holdingSlug":"ACME"'),
      validRaw.replace('http://127.0.0.1:3104', 'http://forged.example.test'),
    ]) {
      const env = { ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG: raw } as unknown as NodeJS.ProcessEnv;
      await expect(nativeEngineeringPriorRead('company-1', 'abcdef123456', env)).rejects.toMatchObject({
        code: raw === undefined || raw === '' ? 'NATIVE_PLATFORM_ENGINEERING_CONFIG_REQUIRED' : 'NATIVE_PLATFORM_ENGINEERING_CONFIG_INVALID',
      });
    }
  });

  test('unbounded read inputs fail closed before any transport', async () => {
    await expect(nativeEngineeringPriorRead('', 'abcdef123456', { ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG: validRaw } as unknown as NodeJS.ProcessEnv)).rejects.toMatchObject({ code: 'NATIVE_PLATFORM_ENGINEERING_READ_INPUT_INVALID' });
    await expect(nativeEngineeringPriorRead('company-1', 'xyz', { ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG: validRaw } as unknown as NodeJS.ProcessEnv)).rejects.toMatchObject({ code: 'NATIVE_PLATFORM_ENGINEERING_READ_INPUT_INVALID' });
    await expect(nativeEngineeringPriorRead('company-1', 'abcdef123456', {} as unknown as NodeJS.ProcessEnv)).rejects.toMatchObject({ code: 'NATIVE_PLATFORM_ENGINEERING_CONFIG_REQUIRED' });
  });

  test('active config and inputs fail closed exactly like prior', async () => {
    for (const raw of [
      undefined,
      '',
      '{',
      validRaw.replace('4099', '3100'),
      validRaw.replace('4099', '8080'),
      validRaw.replace('"timeoutMs":1000', '"timeoutMs":100'),
      validRaw.replace('"holdingSlug":"acme"', '"holdingSlug":"ACME"'),
      validRaw.replace('http://127.0.0.1:3104', 'http://forged.example.test'),
    ]) {
      const env = { ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG: raw } as unknown as NodeJS.ProcessEnv;
      await expect(nativeEngineeringActiveRead('company-1', validActiveQuery, env)).rejects.toMatchObject({
        code: raw === undefined || raw === '' ? 'NATIVE_PLATFORM_ENGINEERING_CONFIG_REQUIRED' : 'NATIVE_PLATFORM_ENGINEERING_CONFIG_INVALID',
      });
    }
    const env = { ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG: validRaw } as unknown as NodeJS.ProcessEnv;
    for (const [companyId, query] of [
      ['', validActiveQuery],
      ['company-1', { ...validActiveQuery, run: 'xyz' }],
      ['company-1', { ...validActiveQuery, sourceFingerprint: 'a'.repeat(63), softwareVersion: `release-${'a'.repeat(63)}` }],
      ['company-1', { ...validActiveQuery, softwareVersion: 'other' }],
      ['company-1', { ...validActiveQuery, fileManifestSha256: 'zz' }],
    ] as const) {
      await expect(nativeEngineeringActiveRead(companyId, query, env)).rejects.toMatchObject({ code: 'NATIVE_PLATFORM_ENGINEERING_READ_INPUT_INVALID' });
    }
  });

  test('active client posts the exact bounded body and parses only boolean data', async () => {
    const seen: { url?: string; method?: string; headers: Record<string, string | string[] | undefined>; body?: string }[] = [];
    let reply: { status: number; text: string } = { status: 200, text: JSON.stringify({ data: true }) };
    const server = createServer((request, response) => {
      const chunks: Buffer[] = [];
      request.on('data', chunk => chunks.push(Buffer.from(chunk)));
      request.on('end', () => {
        seen.push({ url: request.url, method: request.method, headers: request.headers, body: Buffer.concat(chunks).toString('utf8') });
        response.writeHead(reply.status, { 'content-type': 'application/json' });
        response.end(reply.text);
      });
    });
    await new Promise<void>(resolvePromise => server.listen(0, '127.0.0.1', resolvePromise));
    try {
      const { port } = server.address() as AddressInfo;
      const env = {
        ERPX_NATIVE_PLATFORM_ENGINEERING_CONFIG: JSON.stringify({
          privateBaseUrl: `http://127.0.0.1:${port}`,
          holdingSlug: 'acme',
          holdingId: 'H001',
          origin: 'http://127.0.0.1:3104',
          timeoutMs: 5000,
        }),
      } as unknown as NodeJS.ProcessEnv;
      await expect(nativeEngineeringActiveRead('company-1', validActiveQuery, env)).resolves.toBe(true);
      expect(seen).toHaveLength(1);
      expect(seen[0]?.method).toBe('POST');
      expect(seen[0]?.url).toBe('/api/v1/holdings/acme/platform/engineering-verification/read/active');
      expect(JSON.parse(seen[0]?.body ?? '{}')).toEqual({
        companyId: 'company-1',
        run: validActiveQuery.run,
        sourceFingerprint: validActiveQuery.sourceFingerprint,
        softwareVersion: validActiveQuery.softwareVersion,
        fileManifestSha256: validActiveQuery.fileManifestSha256,
      });
      expect(seen[0]?.headers.origin).toBe('http://127.0.0.1:3104');
      expect(seen[0]?.headers['x-erpx-context-company']).toBe('H001');

      reply = { status: 200, text: JSON.stringify({ data: false }) };
      await expect(nativeEngineeringActiveRead('company-1', validActiveQuery, env)).resolves.toBe(false);
      reply = { status: 200, text: JSON.stringify({ data: 'true' }) };
      await expect(nativeEngineeringActiveRead('company-1', validActiveQuery, env)).rejects.toMatchObject({ code: 'NATIVE_PLATFORM_ENGINEERING_READ_RESPONSE_INVALID' });
      reply = { status: 503, text: '{}' };
      await expect(nativeEngineeringActiveRead('company-1', validActiveQuery, env)).rejects.toMatchObject({ code: 'NATIVE_PLATFORM_ENGINEERING_READ_FAILED' });
      reply = { status: 200, text: 'not json' };
      await expect(nativeEngineeringActiveRead('company-1', validActiveQuery, env)).rejects.toMatchObject({ code: 'NATIVE_PLATFORM_ENGINEERING_READ_UNAVAILABLE' });
    } finally {
      await new Promise<void>(resolvePromise => server.close(() => resolvePromise()));
    }
  });

  test('the active TS client is bound to the native route; reply-guard stays retired', () => {
    const client = source('adapters/native-engineering-verification-read/client.ts');
    expect(client).toContain('nativeEngineeringActiveRead');
    expect(client).toContain('/platform/engineering-verification/read/active');
    expect(client).not.toContain('nativeEngineeringReplyGuard');
    const http = source('adapters/native_engineering_verification_read_http.rs');
    expect(http).toContain('/platform/engineering-verification/read/active');
    expect(http).toContain('/platform/engineering-verification/read/reply-guard');
  });

  test('isolatedEngineeringVerification keeps identity on the caller database and the roster fence transactional', () => {
    const engineering = source('adapters/engineering-verification.ts');
    expect(engineering).toContain('nativeEngineeringActiveRead(companyId, { run: context.run, sourceFingerprint: context.sourceFingerprint, softwareVersion: context.softwareVersion, fileManifestSha256: context.fileManifestSha256 })');
    expect(engineering).toContain('erpx_browser_${context.run}_h001_db');
    expect(engineering).toContain('erpx_browser_${context.run}_h002_db');
    expect(engineering).toContain('erpx_browser_${context.run}_h003_db');
    expect(engineering).toContain('if (context.nativeRoster) {');
    expect(engineering).toContain('selectOneSql(` WHERE ${predicate}`)');
  });

  test('the TypeScript prior SQL is deleted and the consumer is bound to the native client', () => {
    const engineering = source('adapters/engineering-verification.ts');
    const client = source('adapters/native-engineering-verification-read/client.ts');
    expect(engineering).toContain('from "./native-engineering-verification-read/client"');
    expect(engineering).toContain('prior: (companyId, run) => nativeEngineeringPriorRead(companyId, run)');
    expect(engineering).not.toContain('SELECT source_fingerprint,software_version,release_manifest_sha256 FROM engineering_verification_contexts');
    expect(client).not.toMatch(/\bSELECT\b/);
    expect(client).toContain('nativeEngineeringPriorRead');
    expect(client).toContain('/platform/engineering-verification/read/prior');
  });

  test('the native owner HTTP binding is exported for the lead mount', () => {
    const http = source('adapters/native_engineering_verification_read_http.rs');
    const publicEntry = source('public/native_engineering_verification_read_http.rs');
    const adapters = source('adapters/mod.rs');
    expect(http).toContain('engineering_verification_read_http_router');
    expect(http).toContain('/platform/engineering-verification/read/prior');
    expect(http).toContain('EngineeringVerificationReadHttpBackend');
    expect(publicEntry).toContain('engineering_verification_read_http_router');
    expect(adapters).toContain('pub mod native_engineering_verification_read_http;');
  });

  test('retirement:ts-statements drops the deleted prior statement', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    expect(total).toBe(0);
    expect(total).toBeLessThan(21);
  });

  test('active and reply-guard native routes exist and TS statements are owner-local renderings', () => {
    const engineering = source('adapters/engineering-verification.ts');
    const reply = source('adapters/collaboration-reply-rollout.ts');
    const http = source('adapters/native_engineering_verification_read_http.rs');
    const client = source('adapters/native-engineering-verification-read/client.ts');
    const nativeRead = source('adapters/native_engineering_verification_read.rs');
    const nativeApp = source('application/native_engineering_verification_read.rs');
    const nativePublic = source('public/native_engineering_verification_read.rs');

    // Neither TS adapter owns the context inline statement any more: the
    // synchronous predicate fragment (kept for its SqlStatement callers in
    // server-pms and the other owners) renders through the owner-local head,
    // the plain async active read goes to the native client, and the reply
    // adapter still renders through the native lock head.
    expect(engineering).toContain("releaseTableExistsSql('engineering_verification_contexts engineering'");
    expect(engineering).not.toContain('EXISTS(SELECT 1 FROM engineering_verification_contexts engineering');
    expect(reply).toContain("nativePlatformLock(db,'pl_lock_engineering_reply',[company])");
    expect(reply).not.toContain('SELECT company_id FROM engineering_verification_contexts');

    // Native reads and routes exist and the mounted backend serves them.
    expect(http).toContain('/platform/engineering-verification/read/active');
    expect(http).toContain('/platform/engineering-verification/read/reply-guard');
    expect(http).toContain('fn active<');
    expect(http).toContain('fn reply_rollout_guard<');
    expect(client).toContain('nativeEngineeringActiveRead');
    expect(client).not.toContain('nativeEngineeringReplyGuard');
    expect(nativeRead).toContain('pub const ACTIVE_SQL');
    expect(nativeRead).toContain('pub const REPLY_ROLLOUT_GUARD_SQL');
    expect(nativeRead).toContain('SELECT company_id FROM engineering_verification_contexts WHERE company_id=$1 FOR SHARE');
    expect(nativeApp).toContain('pub async fn read_active');
    expect(nativeApp).toContain('pub async fn read_reply_rollout_guard');
    expect(nativePublic).toContain('read_active');
    expect(nativePublic).toContain('read_reply_rollout_guard');
  });
});
