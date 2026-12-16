import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('server-only', () => ({}));

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const routePath =
  'platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/iam/[[...path]]/route.ts';

/**
 * Route-gone pin for the holdings IAM catch-all. The TS catch-all and the
 * admin/people stubs are deleted (840852797b); the native axum handlers in
 * modules/identity-access/server/src/adapters/ are the sole path, merged
 * in platform/composition/src/private_development_api.rs and forwarded
 * straight to the native origin by the dev-proxy catalogue
 * (scripts/local/native-api-paths.json). This test pins the Rust route
 * literals, the composition merges, the catalogue forwarding, and the
 * absence of every TS route file.
 */
describe('holdings iam catch-all branch pin', () => {
  afterEach(() => {
    delete process.env.ERPX_NATIVE_IAM_CONFIG;
  });

  it('retires the workplace route and its admin/people app re-exports', () => {
    expect(existsSync(resolve(root, routePath)), routePath).toBe(false);
    const suffix = 'api/v1/holdings/[holdingSlug]/iam/[[...path]]/route.ts';
    for (const app of ['admin', 'people']) {
      const file = `apps/${app}/src/app/${suffix}`;
      expect(existsSync(resolve(root, file)), file).toBe(false);
    }
  });

  it('maps every TS branch to an exact native axum route literal', () => {
    const roles = read('modules/identity-access/server/src/adapters/iam_roles_http.rs');
    expect(roles).toContain('"/api/v1/holdings/{holding_slug}/iam/roles"');
    expect(roles).toContain('"/api/v1/holdings/{holding_slug}/iam/reviews/{review_id}/decide"');
    expect(roles).toContain('"/api/v1/holdings/{holding_slug}/iam/access-reviews"');
    expect(roles).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/access-review-items/{item_id}/decide"',
    );
    expect(roles).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/access-reviews/{campaign_id}/cancel"',
    );

    const userManagement = read(
      'modules/identity-access/server/src/adapters/user_management_http.rs',
    );
    expect(userManagement).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/user-management/preview"',
    );
    expect(userManagement).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/user-management/save"',
    );
    expect(userManagement).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/user-management/reviews/{review_id}/decide"',
    );

    const assignment = read(
      'modules/identity-access/server/src/adapters/assignment_http.rs',
    );
    expect(assignment).toContain('"/api/v1/holdings/{holding_slug}/iam/assignments"');
    expect(assignment).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/assignments/{assignment_id}/revoke"',
    );

    const connection = read(
      'modules/identity-access/server/src/adapters/directory_connection_http.rs',
    );
    expect(connection).toContain('"/api/v1/holdings/{holding_slug}/iam/connections"');
    expect(connection).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/connections/{connection_id}/test"',
    );
    expect(connection).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/connections/{connection_id}/activate"',
    );
    expect(connection).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/connections/{connection_id}/disable"',
    );

    const relationships = read(
      'modules/identity-access/server/src/adapters/people_access_http.rs',
    );
    expect(relationships).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/people-relationships"',
    );
    expect(relationships).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/people-relationships/preview"',
    );
    expect(relationships).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/people-relationships/apply"',
    );

    const grants = read(
      'modules/identity-access/server/src/adapters/people_grants_http.rs',
    );
    expect(grants).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/people-access/preview"',
    );
    expect(grants).toContain(
      '"/api/v1/holdings/{holding_slug}/iam/people-access/apply"',
    );
  });

  it('keeps every native router merged in the composition', () => {
    const gateway = read('platform/composition/src/private_development_api.rs');
    expect(gateway).toContain('iam_roles_reviews_http_router(');
    expect(gateway).toContain('user_management_http_router(');
    expect(gateway).toContain('iam_assignment_http_router(');
    expect(gateway).toContain('directory_connection_http_router(');
    expect(gateway).toContain('people_relationships_http_router(');
    expect(gateway).toContain('people_grants_http_router(');
  });

  it('native-serves every iam family; no TS route remains', () => {
    const catalogue = JSON.parse(
      read('scripts/local/native-api-paths.json'),
    ) as { holdingPrefixes?: string[]; holdingPaths?: { path: string }[] };
    const paths = [
      ...(catalogue.holdingPrefixes ?? []),
      ...(catalogue.holdingPaths ?? []).map((entry) => entry.path),
    ];
    // Assignments, connections and the POST families below are forwarded
    // straight to the native origin; the TS catch-all is retained until
    // its branches are deleted and row 8 callers are repointed.
    expect(paths.filter((path) => path.startsWith('iam'))).toEqual([
      'iam/assignments',
      'iam/assignments/{id}/revoke',
      'iam/connections',
      'iam/connections/{id}/test',
      'iam/connections/{id}/activate',
      'iam/connections/{id}/disable',
      'iam/roles',
      'iam/reviews/{id}/decide',
      'iam/access-reviews',
      'iam/access-reviews/{id}/cancel',
      'iam/access-review-items/{id}/decide',
      'iam/user-management/preview',
      'iam/user-management/save',
      'iam/user-management/reviews/{id}/decide',
      'iam/people-relationships',
      'iam/people-relationships/preview',
      'iam/people-relationships/apply',
      'iam/people-access/preview',
      'iam/people-access/apply',
    ]);
    const gateway = read('platform/composition/src/private_development_api.rs');
    expect(gateway).toContain('["", "api", "v1", "holdings", _, "iam", "assignments"]');
    expect(gateway).toContain('"iam",\n                "connections"');
    // The TS catch-all is deleted with every branch; pin its absence.
    expect(existsSync(resolve(root, routePath)), routePath).toBe(false);
  });
});
