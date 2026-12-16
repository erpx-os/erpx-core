import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

// Route-gone pin for POST /api/v1/holdings/{holdingSlug}/talent
// (run-20261211-g5-lead-r16). The TS singular route is deleted: the exact
// native dispatcher is mounted in composition behind the gateway entry,
// so Rust is the only implementation of the exact path.
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath = 'products/recruit/ui/src/routes/api/v1/holdings/[holdingSlug]/talent/route.ts';
const appPath = 'apps/recruit/src/app/api/v1/holdings/[holdingSlug]/talent/route.ts';

describe('talent singular route deleted; native dispatcher is the only exact-path POST', () => {
  it('has no TS route file, app re-export, or package export left', () => {
    expect(existsSync(resolve(root, routePath))).toBe(false);
    expect(existsSync(resolve(root, appPath))).toBe(false);
    const pkg = JSON.parse(read('products/recruit/ui/package.json')) as {
      exports?: Record<string, string>;
    };
    expect(pkg.exports?.['./routes/api/v1/holdings/[holdingSlug]/talent/route']).toBeUndefined();
  });

  it('keeps the exact native dispatcher, its composition mount, and the gateway entry', () => {
    const dispatcher = read('modules/talent/server/src/adapters/talent_dispatcher_http.rs');
    expect(dispatcher).toContain('pub fn talent_dispatcher_http_router(');
    expect(dispatcher).toContain('post(exact_talent_command)');
    const composition = read('platform/composition/src/private_development_api.rs');
    expect(composition).toContain(
      'erpx_talent_server::public::talent_dispatcher_http::talent_dispatcher_http_router(',
    );
    expect(composition).toContain('talent_dispatcher_targets.push(');
    const paths = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    expect(paths.holdingPaths).toContainEqual({ method: 'POST', path: 'talent' });
  });

  it('keeps every subresource branch the singular route dispatched to', () => {
    const lifecycle = read('modules/talent/server/src/adapters/talent_http.rs');
    expect(lifecycle).toContain('post(create_candidate)');
    expect(lifecycle).toContain('get(read_candidate_privacy).post(change_candidate_privacy)');
    expect(lifecycle).toContain('post(change_application)');
    expect(lifecycle).toContain('post(change_proposal)');
    expect(lifecycle).toContain('post(change_offer)');
    const requisition = read('modules/talent/server/src/adapters/requisition_http.rs');
    expect(requisition).toContain('get(read_workspace).post(create_requisition)');
    expect(requisition).toContain('get(read_detail).post(change_requisition)');
    // The browser sender still targets the exact singular path, now native-only.
    expect(read('modules/talent/ui/src/lib/command.ts')).toContain(
      'send(`/api/v1${base}/talent`',
    );
  });
});
