import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

// Landed with the idx47 deletion commit: the workplace TS handler is
// gone; the native Projects intake router owns the exact alias path
// PUT .../attachment-sets/{setId}/uploads/{uploadId}/content.
// Mirrors tests/unit/files/ordinary-attachment-content-route-gone.test.ts.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const handler =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/attachment-sets/[setId]/uploads/[uploadId]/content/route.ts';
const aliasPath =
  '/api/v1/holdings/{holding_slug}/attachment-sets/{set_id}/uploads/{upload_id}/content';

describe('project attachment upload content route is retired native alias', () => {
  it('has no Next route for the upload content PUT', () => {
    expect(existsSync(resolve(root, handler)), handler).toBe(false);
  });

  it('registers the exact native gateway path once', () => {
    const paths = JSON.parse(read('scripts/local/native-api-paths.json'));
    const hits = paths.holdingPaths.filter(
      (entry: { method: string; path: string }) =>
        entry.method === 'PUT' &&
        entry.path === 'attachment-sets/{setId}/uploads/{uploadId}/content',
    );
    expect(hits).toHaveLength(1);
  });

  it('serves the alias from the native intake router backed by composition', () => {
    const http = read('modules/projects/server/src/adapters/project_attachment_intake_http.rs');
    expect(http).toContain(`"${aliasPath}"`);
    expect(http).toContain('put(complete_set)');
    expect(http).toContain('fn complete_set');
    expect(http).toContain('ProjectAttachmentCompleteSetHttpRequest');
    const executor = read('modules/files/server/src/adapters/project_attachment_intake.rs');
    expect(executor).toContain('expected_set_id: Option<&str>');
    expect(executor).toContain('ATTACHMENT_UPLOAD_NOT_FOUND');
    const composition = read('platform/composition/src/projects.rs');
    expect(composition).toContain('complete_project_attachment_set_upload');
    expect(composition).toContain('Some(set_id.as_str())');
  });

  it('planned gateway entry matches every registered Holding without a rewrite', () => {
    const gateway = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .map(
          ({ hostname, holdingSlug }) =>
            `${hostname}|PUT|/api/v1/holdings/${holdingSlug}/attachment-sets/{setId}/uploads/{uploadId}/content`,
        )
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const path = `/api/v1/holdings/${holdingSlug}/attachment-sets/set-1/uploads/upload-1/content`;
      expect(nativeApiPath(gateway, path, hostname, 'PUT'), hostname).toBe(true);
      expect(nativeApiPath(gateway, path, hostname, 'GET'), hostname).toBe(false);
      expect(nativeApiPath(gateway, path, hostname, 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, path, 'unregistered.example.test', 'PUT')).toBe(false);
    }
  });
});
