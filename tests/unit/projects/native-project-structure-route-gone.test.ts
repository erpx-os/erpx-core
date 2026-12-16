import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const retired = [
  'modules/projects/ui/src/routes/api/v1/holdings/[holdingSlug]/projects/[id]/structure/route.ts',
  'apps/compat/src/app/api/v1/holdings/[holdingSlug]/projects/[id]/structure/route.ts',
  'apps/projects/src/app/api/v1/holdings/[holdingSlug]/projects/[id]/structure/route.ts',
];
const rustPath = '/api/v1/holdings/{holding_slug}/projects/{project_id}/structure';

describe('project structure route gone (native-owned POST)', () => {
  it('has no Next handler and no app re-export', () => {
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps the native axum POST router and its composition mount', () => {
    const http = read('modules/projects/server/src/adapters/project_structure_http.rs');
    expect(http).toContain('pub fn project_structure_router');
    expect(http).toContain(`"${rustPath}"`);
    expect(http).toContain('post(structure)');
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain('project_structure_http::project_structure_router(');
  });

  it('keeps the exact native-api-paths pin for projects/{id}/structure', () => {
    const gateway = read('scripts/local/native-api-paths.json');
    expect(gateway).toContain('"method": "POST"');
    expect(gateway).toContain('"path": "projects/{id}/structure"');
    const env = {
      ERPX_DEV_NATIVE_PATHS:
        'acme.jesadakorn.com|POST|/api/v1/holdings/{holding}/projects/{id}/structure',
    } as unknown as NodeJS.ProcessEnv;
    const path = '/api/v1/holdings/acme/projects/p1/structure';
    expect(nativeApiPath(env, path, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, path, 'acme.jesadakorn.com', 'GET')).toBe(false);
  });
});
