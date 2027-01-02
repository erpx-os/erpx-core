import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { expandNativeApiPaths, loadNativeApiPaths } from '../../../scripts/local/native-api-paths';
import { nativeApiPath } from '../../../scripts/local/native-api-proxy';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const retired = [
  'modules/projects/ui/src/routes/api/v1/holdings/[holdingSlug]/projects/[[...path]]/route.ts',
  'apps/projects/src/app/api/v1/holdings/[holdingSlug]/projects/[[...path]]/route.ts',
];
const pins: [string, string][] = [
  ['GET', 'projects/{id}/work-logs'],
  ['POST', 'projects'],
  ['POST', 'projects/{id}'],
  ['POST', 'projects/{id}/milestones'],
  ['POST', 'projects/{id}/milestones/{record_id}'],
  ['POST', 'projects/{id}/milestones/{record_id}/transition'],
  ['POST', 'projects/{id}/work-logs'],
  ['POST', 'projects/{id}/work-logs/{record_id}'],
  ['POST', 'projects/{id}/work-logs/{record_id}/review'],
  ['GET', 'projects/{id}/cost-allocations'],
  ['GET', 'projects/{id}/cost-sources'],
  ['POST', 'projects/{id}/cost-allocations'],
  ['POST', 'projects/{id}/cost-allocations/{record_id}/decision'],
  ['POST', 'projects/{id}/work-logs/{record_id}/decision'],
  ['GET', 'projects/{id}/wbs'],
  ['GET', 'projects/{id}/graph'],
  ['GET', 'projects/{id}/task-creation'],
  ['GET', 'projects/{id}/attachment-sets'],
];

describe('projects catch-all route gone (native-owned GET/POST)', () => {
  it('has no Next handler and no app re-export', () => {
    for (const file of retired) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('keeps the native axum catch-all router and its composition mount', () => {
    const http = read('modules/projects/server/src/adapters/project_catchall_http.rs');
    expect(http).toContain('pub fn projects_catchall_router');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/projects"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/projects/{*path}"');
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain(
      'project_catchall_http::projects_catchall_router(',
    );
    expect(composition).toContain('ReceiptVerifyingProjectsCatchallBackend');
    expect(composition).toContain('DelegatingProjectsCatchallBackend');
  });

  it('keeps an exact native-api-paths pin for every catch-all subpath', () => {
    const gateway = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const [method, path] of pins) {
      expect(gateway.holdingPaths, `${method} ${path}`).toContainEqual({ method, path });
    }
    const expanded = expandNativeApiPaths(
      loadNativeApiPaths(resolve(root, 'scripts/local/native-api-paths.json')),
      [{ hostname: 'acme.jesadakorn.com', holdingSlug: 'acme' }],
    );
    const liveEnv = { ERPX_DEV_NATIVE_PATHS: expanded.paths } as unknown as NodeJS.ProcessEnv;
    const liveBase = '/api/v1/holdings/acme/projects/p1';
    expect(nativeApiPath(liveEnv, '/api/v1/holdings/acme/projects', 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(liveEnv, liveBase, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/milestones`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/cost-allocations`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/cost-allocations?view=all`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/cost-sources`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/cost-allocations`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/cost-allocations/a1/decision`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/work-logs/l1/decision`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/wbs`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/graph`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/task-creation`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/attachment-sets`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(liveEnv, `${liveBase}/cost-sources`, 'acme.jesadakorn.com', 'POST')).toBe(false);
    expect(nativeApiPath(liveEnv, '/api/v1/holdings/northstar/projects', 'northstar.jesadakorn.com', 'POST')).toBe(false);
    const env = {
      ERPX_DEV_NATIVE_PATHS: pins
        .map(
          ([method, path]) =>
            `acme.jesadakorn.com|${method}|/api/v1/holdings/{holding}/${path}`,
        )
        .join(','),
    } as unknown as NodeJS.ProcessEnv;
    const base = '/api/v1/holdings/acme/projects/p1';
    expect(nativeApiPath(env, `${base}/work-logs`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(env, '/api/v1/holdings/acme/projects', 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, base, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/milestones`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/milestones/m1`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/milestones/m1/transition`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/work-logs`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/work-logs/l1`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/work-logs/l1/review`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/cost-allocations`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(env, `${base}/cost-sources`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(env, `${base}/cost-allocations`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/cost-allocations/a1/decision`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/work-logs/l1/decision`, 'acme.jesadakorn.com', 'POST')).toBe(true);
    expect(nativeApiPath(env, `${base}/wbs`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(env, `${base}/graph`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(env, `${base}/task-creation`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(env, `${base}/attachment-sets`, 'acme.jesadakorn.com', 'GET')).toBe(true);
    expect(nativeApiPath(env, `${base}/milestones/m1/transition`, 'acme.jesadakorn.com', 'GET')).toBe(false);
  });
});
