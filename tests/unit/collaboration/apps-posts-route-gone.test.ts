import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/posts/[id]';
const routes = [
  `products/apps/ui/src/routes/${suffix}/route.ts`,
  `products/apps/ui/src/routes/${suffix}/ai-drafts/route.ts`,
  `products/apps/ui/src/routes/${suffix}/task/route.ts`,
  `products/apps/ui/src/routes/${suffix}/task-source/route.ts`,
  `apps/launcher/src/app/${suffix}/route.ts`,
  `apps/launcher/src/app/${suffix}/ai-drafts/route.ts`,
  `apps/launcher/src/app/${suffix}/task/route.ts`,
  `apps/launcher/src/app/${suffix}/task-source/route.ts`,
];
const handler = 'modules/collaboration/server/src/adapters/social_http.rs';
const gateway = 'platform/composition/src/private_development_api.rs';
const composition = 'platform/composition/src/collaboration.rs';
const laneMounts = 'platform/composition/src/native_lane_mounts.rs';

describe('posts routes retained on TypeScript beta blockers', () => {
  it('keeps every posts route because no branch is fully native-owned', () => {
    // Blockers: GET postView is registered on the native social router but
    // the composition post-detail port is unbound (fail-closed default),
    // POST postAction fallback (delete/edit comment), ai-drafts
    // createAiDraft, task saveTask and task-source sourceSnapshot are
    // TypeScript services; the native task/task-source beta router is not
    // mounted in composition.
    expect(routes).toHaveLength(8);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(true);
    expect(read(routes[0])).toContain('betaHandler("post")');
    expect(read(routes[1])).toContain('betaHandler("ai-drafts")');
    expect(read(routes[2])).toContain('betaHandler("task")');
    expect(read(routes[3])).toContain('betaHandler("task-source")');
  });

  it('registers native post-detail and stories reads, but the composition post-detail port stays unbound', () => {
    const http = read(handler);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/feed/{post_id}/comments"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/feed/{post_id}/actions"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/feed/{post_id}/reports"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}/comments"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}"');
    expect(http).toContain('get(read_post_detail)');
    // The retained betaHandler("post") wraps success in
    // canonicalDestinationLinks; the native detail read must do the same
    // for linked-source hrefs before the gateway can admit it.
    expect(http).toContain('canonical_destination_links(&post)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/stories"');
    expect(http).toContain('SOCIAL_POST_DETAIL_PORT_UNAVAILABLE');
    for (const absent of [
      '/posts/{post_id}/ai-drafts',
      '/posts/{post_id}/task',
      '/posts/{post_id}/task-source',
    ]) {
      expect(http, absent).not.toContain(absent);
    }
    const bound = read(composition);
    expect(bound).toContain("fn stories<'a>(");
    expect(bound).not.toContain('post_detail');
  });

  it('records the beta_router refusal: documented gaps, no task creator, no mount', () => {
    const betaHttp = read('modules/collaboration/server/src/adapters/beta_http.rs');
    expect(betaHttp).toContain('pub fn beta_router(');
    expect(betaHttp).toContain('"/api/v1/holdings/{holding_slug}/beta/home"');
    expect(betaHttp).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}/task-source"');
    expect(betaHttp).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}/task"');
    expect(betaHttp).toContain('has no route here');
    const betaPg = read('modules/collaboration/server/src/adapters/beta_pg.rs');
    // Collaboration-provable gaps: these need composition ports, so the
    // native beta reads cannot claim byte parity with the TS betaHandler yet.
    expect(betaPg).toContain('purchase presentation and handover receipts are');
    expect(betaPg).toContain('post files and tracking state are not read here');
    expect(betaPg).toContain('BETA_TASK_CREATOR_UNAVAILABLE');
    expect(betaPg).toContain('pub trait BetaTaskCreator');
    expect(betaPg).toContain('Existence-only approximation of the PMS owner read');
    expect(read(composition)).not.toContain('BetaTaskCreator');
    expect(read(composition)).not.toContain('PgBetaBackend');
    expect(read(gateway)).not.toContain('beta_router(');
    expect(read(laneMounts)).not.toContain('beta_router(');
  });

  it('retires the stories TS route to the native social handler', () => {
    const stories = `products/apps/ui/src/routes/${'api/v1/holdings/[holdingSlug]/stories'}/route.ts`;
    expect(existsSync(resolve(root, stories)), stories).toBe(false);
    expect(read(handler)).toContain('"/api/v1/holdings/{holding_slug}/stories"');
    expect(read(handler)).toContain('get(read_stories).post(create_story)');
    const paths = JSON.parse(read('scripts/local/native-api-paths.json')) as { holdingPaths: { method: string; path: string }[] };
    for (const method of ['GET', 'POST']) expect(paths.holdingPaths).toContainEqual({ method, path: 'stories' });
    expect(read(gateway)).toContain('social_router(social_targets)');
  });

  it('mounts the social router and gates only comments and source-entry posts', () => {
    const gate = read(gateway);
    expect(gate).toContain('social_router(social_targets)');
    expect(gate).toContain('"posts", _, "comments"');
    expect(gate).toContain('"posts", _, "source-entry"');
    expect(gate).not.toContain('beta_router(');
    expect(read(laneMounts)).not.toContain('beta_router(');
  });
});
