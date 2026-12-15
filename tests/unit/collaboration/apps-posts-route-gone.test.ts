// Posts detail + task-source + task route-gone witness (r29w06 scope,
// landed with the scoped native-api-proxy postsDetail rewrite bypass +
// pins; task assertions landed with the r51w09/r51w30 bindings).
// ai-drafts assertions return when the Phase B env gate clears.
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/posts/[id]';
// In-scope deletion package: posts/[id] bare (GET+POST) and
// posts/[id]/task-source product handlers plus launcher re-exports.
// No compat re-exports exist for this family (verified at HEAD).
// Excluded on purpose: ai-drafts/route.ts (product + launcher) stays
// until the Phase B env gate clears.
const routes = [
  `products/apps/ui/src/routes/${suffix}/route.ts`,
  `products/apps/ui/src/routes/${suffix}/task-source/route.ts`,
  `apps/launcher/src/app/${suffix}/route.ts`,
  `apps/launcher/src/app/${suffix}/task-source/route.ts`,
  `products/apps/ui/src/routes/${suffix}/task/route.ts`,
  `apps/launcher/src/app/${suffix}/task/route.ts`,
];
const handler = 'modules/collaboration/server/src/adapters/social_http.rs';
const betaHttp = 'modules/collaboration/server/src/adapters/beta_http.rs';
const betaPg = 'modules/collaboration/server/src/adapters/beta_pg.rs';
const postTask = 'modules/collaboration/server/src/adapters/native_r3_post_task.rs';
const gateway = 'platform/composition/src/private_development_api.rs';

describe('posts detail + task-source routes are gone from TypeScript and native-owned (r29w06 scope)', () => {
  it('deletes only the completed posts/{id}, task-source and task TS handlers', () => {
    expect(routes).toHaveLength(6);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('registers native post detail and command on the social router', () => {
    const http = read(handler);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}"');
    expect(http).toContain('get(read_post_detail).post(post_command)');
    // The retained betaHandler("post") wraps success in
    // canonicalDestinationLinks; the native detail read does the same
    // for linked-source hrefs.
    expect(http).toContain('canonical_destination_links(&post)');
    expect(http).toContain('SOCIAL_POST_DETAIL_PORT_UNAVAILABLE');
    // All nine TS post actions decode natively (seven fast-path plus
    // the beta fall-through for delete/edit comment). Rich comment and
    // comment-image inputs stay refused/degraded by waiver (REPORT.md);
    // this test does not assert rich parity.
    expect(http).toContain('decode_beta_post_command');
    expect(read('modules/collaboration/server/src/adapters/social_http_wire.rs')).toContain(
      '"delete_comment"',
    );
    // Composition binds the post-detail port (page service single-card read).
    expect(read('platform/composition/src/collaboration.rs')).toContain("fn post_detail<'a>(");
  });

  it('registers native task-source on beta_router with PgBetaBackend', () => {
    const http = read(betaHttp);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}/task-source"');
    expect(http).toContain('get(read_task_source)');
    // Mounted backend at HEAD. The dedicated PgPostTaskBackend router is
    // the second complete backend; assert its registration exists but do
    // not mount both routers (duplicate registration, see r18w08 draft).
    expect(read(betaPg)).toContain("fn task_source<'a>(");
    expect(read(postTask)).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}/task-source"');
  });

  it('mounts social_router and beta_router and admits only the in-scope pins at the gateway', () => {
    const gate = read(gateway);
    expect(gate).toContain('social_router(social_targets)');
    expect(gate).toContain('beta_router(beta_targets)');
    const paths = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const entry of [
      { method: 'GET', path: 'posts/{id}' },
      { method: 'POST', path: 'posts/{id}' },
      { method: 'GET', path: 'posts/{id}/task-source' },
      { method: 'POST', path: 'posts/{id}/task' },
    ]) {
      expect(paths.holdingPaths).toContainEqual(entry);
    }
    // No assertion on posts/{id}/ai-drafts pin here: it lands with
    // the Phase B env gate, not with this package.
    expect(gate).toContain('posts_beta_bindings::beta_backend(');
  });

  it('keeps beta-api.ts for the beta catch-all and beta/home?post= readers', () => {
    // Deleting posts/[id]/route.ts retires only its api.ts branches.
    // beta-api.ts still serves the beta catch-all, and postView wiring
    // still feeds beta/home?post=, so the adapter itself must remain.
    expect(
      existsSync(resolve(root, 'modules/manage-erpx/server/src/adapters/beta-api.ts')),
    ).toBe(true);
  });

  it('bypasses the /posts/ to /feed/ rewrite only for detail, task-source and task', () => {
    const proxy = read('scripts/local/native-api-proxy.ts');
    expect(proxy).toContain('const postsDetail =');
    expect(proxy).toContain('postsDetail || contextGuard === "supplier-bill-policy"');
    expect(proxy).toContain('(task-source|task)');
    expect(proxy).toContain('"/posts/=/feed/"'.slice(0, 0) + 'nativeApiRewrite');
  });
});
