import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Landed with the uploads deletion commit: workplace TS handlers are
// gone; the native generic uploads router (native_r3_uploads, PDA
// mounted) owns POST /uploads and PUT /uploads/{id}/content.
// Mirrors tests/unit/files/project-attachment-upload-content-route-gone.test.ts.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const postHandler =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/uploads/route.ts';
const putHandler =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/uploads/[id]/content/route.ts';
const apps = [
  'admin', 'assets', 'finance', 'launcher', 'learn', 'legal',
  'manufacturing', 'people', 'pms', 'pos', 'projects', 'recruit',
  'sales', 'service', 'supply', 'support',
];

describe('generic uploads routes are retired to Rust', () => {
  it('has no Next route for POST uploads or PUT upload content', () => {
    expect(existsSync(resolve(root, postHandler)), postHandler).toBe(false);
    expect(existsSync(resolve(root, putHandler)), putHandler).toBe(false);
    for (const app of apps) {
      expect(
        existsSync(
          resolve(
            root,
            `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/uploads/route.ts`,
          ),
        ),
        app,
      ).toBe(false);
      expect(
        existsSync(
          resolve(
            root,
            `apps/${app}/src/app/api/v1/holdings/[holdingSlug]/uploads/[id]/content/route.ts`,
          ),
        ),
        app,
      ).toBe(false);
    }
  });

  it('registers each exact native gateway path once', () => {
    const paths = JSON.parse(read('scripts/local/native-api-paths.json'));
    expect(
      paths.holdingPaths.filter(
        (entry: { method: string; path: string }) =>
          entry.method === 'POST' && entry.path === 'uploads',
      ),
    ).toHaveLength(1);
    expect(
      paths.holdingPaths.filter(
        (entry: { method: string; path: string }) =>
          entry.method === 'PUT' && entry.path === 'uploads/{id}/content',
      ),
    ).toHaveLength(1);
  });

  it('serves both paths from the native uploads router mounted in PDA', () => {
    const http = read('modules/files/server/src/adapters/native_r3_uploads.rs');
    expect(http).toContain('pub fn uploads_router(');
    expect(http).toContain('contract::CREATE_PATH');
    expect(http).toContain('contract::CONTENT_PATH');
    const pda = read('platform/composition/src/private_development_api.rs');
    expect(pda).toContain('uploads_router(uploads_targets)');
    expect(pda).toContain('"uploads", id, "content"');
  });

  it('planned gateway entries match every registered Holding without a rewrite', () => {
    const gateway = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .flatMap(({ hostname, holdingSlug }) => [
          `${hostname}|POST|/api/v1/holdings/${holdingSlug}/uploads`,
          `${hostname}|PUT|/api/v1/holdings/${holdingSlug}/uploads/{id}/content`,
        ])
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const postPath = `/api/v1/holdings/${holdingSlug}/uploads`;
      expect(nativeApiPath(gateway, postPath, hostname, 'POST'), hostname).toBe(true);
      expect(nativeApiPath(gateway, postPath, hostname, 'PUT'), hostname).toBe(false);
      const putPath = `/api/v1/holdings/${holdingSlug}/uploads/upload-1/content`;
      expect(nativeApiPath(gateway, putPath, hostname, 'PUT'), hostname).toBe(true);
      expect(nativeApiPath(gateway, putPath, hostname, 'GET'), hostname).toBe(false);
      expect(
        nativeApiPath(gateway, postPath, 'unregistered.example.test', 'POST'),
      ).toBe(false);
    }
  });
});
