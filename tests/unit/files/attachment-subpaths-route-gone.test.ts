import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Landed with the files reserve deletion commit: the workplace TS
// handler and its 16 app re-exports are gone; the native generic
// reserve router (attachment_http, PDA mounted) owns
// POST /attachment-sets/{setId}/files. Replaces the stale untracked
// blocker witness formerly at this path. Mirrors
// tests/unit/files/uploads-route-gone.test.ts and
// tests/unit/files/attachment-links-route-gone.test.ts.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handler =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/files/route.ts';
const apps = [
  'admin', 'assets', 'finance', 'launcher', 'learn', 'legal',
  'manufacturing', 'people', 'pms', 'pos', 'projects', 'recruit',
  'sales', 'service', 'supply', 'support',
];

describe('generic attachment-set files reserve route is retired to Rust', () => {
  it('has no Next route for POST attachment-set files', () => {
    expect(existsSync(resolve(root, handler)), handler).toBe(false);
    for (const app of apps) {
      expect(
        existsSync(
          resolve(
            root,
            `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/files/route.ts`,
          ),
        ),
        app,
      ).toBe(false);
    }
  });

  it('package export and app @source lines are gone', () => {
    expect(read('platform/workplace/package.json')).not.toContain(
      'attachment-sets/[setId]/files/route',
    );
    for (const app of apps) {
      expect(
        read(`apps/${app}/src/app/globals.css`),
        app,
      ).not.toContain(
        'holdings/[holdingSlug]/attachment-sets/[setId]/files/route.ts',
      );
    }
  });

  it('registers the exact native gateway path once', () => {
    const paths = JSON.parse(read('scripts/local/native-api-paths.json'));
    expect(
      paths.holdingPaths.filter(
        (entry: { method: string; path: string }) =>
          entry.method === 'POST' && entry.path === 'attachment-sets/{setId}/files',
      ),
    ).toHaveLength(1);
  });

  it('serves the path from the native reserve router mounted in PDA', () => {
    const http = read('modules/files/server/src/adapters/attachment_http.rs');
    expect(http).toContain('pub fn attachment_reserve_file_router(');
    expect(http).toContain('post(reserve_attachment_file)');
    const composition = read('platform/composition/src/files.rs');
    expect(composition).toContain('fn reserve_file');
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('attachment_http::attachment_reserve_file_router(');
    expect(pda).toContain('"attachment-sets", id, "files"');
  });

  it('planned gateway entries match every registered Holding without a rewrite', () => {
    const gateway = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .flatMap(({ hostname, holdingSlug }) => [
          `${hostname}|POST|/api/v1/holdings/${holdingSlug}/attachment-sets/{setId}/files`,
        ])
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const postPath = `/api/v1/holdings/${holdingSlug}/attachment-sets/set-1/files`;
      expect(nativeApiPath(gateway, postPath, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, postPath, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, postPath, hostname, 'PUT'), hostname).toBe(false);
      expect(
        nativeApiPath(gateway, postPath, 'unregistered.example.test', 'POST'),
      ).toBe(false);
    }
  });
});
