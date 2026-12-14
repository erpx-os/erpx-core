import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../../..');
const suffix = 'api/v1/holdings/[holdingSlug]/attachment-links/[linkId]/status/route.ts';
const apps = [
  'recruit', 'launcher', 'learn', 'compat', 'sales', 'projects', 'admin', 'pms',
  'manufacturing', 'supply', 'pos', 'support', 'people', 'finance', 'service', 'legal', 'assets',
] as const;
const retired = [
  `platform/workplace/src/routes/${suffix}`,
  ...apps.map(app => `apps/${app}/src/app/${suffix}`),
];

describe('attachment link status L04 handler is retired', () => {
  it('has no workplace handler and no app re-export for the status read', () => {
    expect(retired).toHaveLength(18);
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('pins GET attachment-links/{linkId}/status to the native Rust transport', () => {
    const pins = JSON.parse(
      readFileSync(resolve(root, 'scripts/local/native-api-paths.json'), 'utf8'),
    ) as { holdingPaths: Array<{ method: string; path: string }> };
    expect(pins.holdingPaths).toContainEqual({
      method: 'GET',
      path: 'attachment-links/{linkId}/status',
    });
  });
});
