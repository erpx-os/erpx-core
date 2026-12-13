import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { holdingHosts } from '@erpx/platform-contracts/holding-hosts';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/attachments/[id]/content/route.ts';
const apps = [
  'admin', 'assets', 'compat', 'finance', 'launcher', 'learn', 'legal',
  'manufacturing', 'people', 'pms', 'pos', 'projects', 'recruit', 'sales',
  'service', 'supply', 'support',
] as const;
const retired = [
  `platform/workplace/src/routes/${suffix}`,
  ...apps.map(app => `apps/${app}/src/app/${suffix}`),
];

describe('ordinary attachment ID content is retired native transport', () => {
  it('has no Next route and no app re-export for the attachment content read', () => {
    expect(retired).toHaveLength(18);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('registers the exact native gateway path once', () => {
    const paths = JSON.parse(read('scripts/local/native-api-paths.json'));
    const hits = paths.holdingPaths.filter(
      (entry: { method: string; path: string }) =>
        entry.method === 'GET' && entry.path === 'attachments/{id}/content',
    );
    expect(hits).toHaveLength(1);
  });

  it('serves the content from the native axum route backed by composition dispatch', () => {
    const http = read('modules/files/server/src/adapters/attachment_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/attachments/{attachment_id}/content"');
    expect(http).toContain('get(content_by_attachment)');
    expect(http).toContain('.content_by_attachment(AttachmentContentHttpByAttachmentRequest {');
    expect(http).toContain('fn ordinary_content_variant');
    expect(http).toContain('fn ordinary_content_response');
    const composition = read('platform/composition/src/files.rs');
    expect(composition).toContain('const CONTENT_BY_ATTACHMENT_LINKS_SQL');
    expect(composition).toContain("CASE l.state WHEN 'bound' THEN 0 ELSE 1 END");
    expect(composition).toContain('fn content_by_attachment');
    expect(composition).toContain('read_attachment_content_by_attachment(');
    for (const reader of [
      'read_brand_link_content',
      'read_messaging_link_content',
      'read_supplier_bill_link_content',
      'read_support_ticket_link_content',
      'read_incident_link_content',
      'read_shared_project_link_content',
      'read_generic_link_content',
    ]) {
      expect(composition, reader).toContain(reader);
    }
    for (const target of [
      '"holding_brand"',
      '"branch_brand"',
      '"company_storefront_brand"',
      '"messaging_room"',
      '"supplier_bill"',
      '"support_ticket"',
      '"support_incident"',
      '"project"',
    ]) {
      expect(composition, target).toContain(target);
    }
    expect(composition.match(/Some\(&expected\)/g)?.length ?? 0).toBeGreaterThanOrEqual(5);
    expect(composition).toContain('ContentVariant::parse(request.variant)');
    expect(composition).toContain('"x-erpx-project-context-missing"');
  });

  it('planned gateway entry matches every registered Holding without a rewrite', () => {
    const gateway = {
      NODE_ENV: 'test' as const,
      ERPX_DEV_NATIVE_PATHS: holdingHosts
        .map(
          ({ hostname, holdingSlug }) =>
            `${hostname}|GET|/api/v1/holdings/${holdingSlug}/attachments/{id}/content`,
        )
        .join(','),
      ERPX_DEV_NATIVE_REWRITES: '',
    };
    for (const { hostname, holdingSlug } of holdingHosts) {
      const path = `/api/v1/holdings/${holdingSlug}/attachments/attachment-1/content`;
      expect(nativeApiPath(gateway, path, hostname, 'GET'), hostname).toBe(true);
      expect(nativeApiPath(gateway, path, hostname, 'POST'), hostname).toBe(false);
      expect(nativeApiPath(gateway, path, 'unregistered.example.test', 'GET')).toBe(false);
    }
  });
});
