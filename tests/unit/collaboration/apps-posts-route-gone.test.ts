import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/posts/[id]';
// The whole posts family is deleted together in one package: the four
// product handlers plus their four launcher re-exports. No compat
// re-exports exist for this family.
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
const aiDrafts = 'modules/collaboration/server/src/adapters/native_r3_post_ai_drafts.rs';
const postTask = 'modules/collaboration/server/src/adapters/native_r3_post_task.rs';
const gateway = 'platform/composition/src/private_development_api.rs';

describe('posts family routes are gone from TypeScript and native-owned', () => {
  it('deletes every posts family TS handler and launcher re-export together', () => {
    expect(routes).toHaveLength(8);
    for (const file of routes) expect(existsSync(resolve(root, file)), file).toBe(false);
  });

  it('registers the native post detail and command on the social router', () => {
    const http = read(handler);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}"');
    expect(http).toContain('get(read_post_detail).post(post_command)');
    // The retained betaHandler("post") wraps success in
    // canonicalDestinationLinks; the native detail read does the same
    // for linked-source hrefs.
    expect(http).toContain('canonical_destination_links(&post)');
    expect(http).toContain('SOCIAL_POST_DETAIL_PORT_UNAVAILABLE');
    // All nine TS post actions decode natively (seven fast-path plus
    // the beta fall-through for delete/edit comment).
    expect(http).toContain('decode_beta_post_command');
    expect(read('modules/collaboration/server/src/adapters/social_http_wire.rs')).toContain(
      '"delete_comment"',
    );
    // Composition binds the post-detail port (page service single-card read).
    expect(read('platform/composition/src/collaboration.rs')).toContain("fn post_detail<'a>(");
  });

  it('registers native ai-drafts and post-task routers with public mounts', () => {
    const ai = read(aiDrafts);
    expect(ai).toContain('pub fn post_ai_drafts_router(');
    expect(ai).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}/ai-drafts"');
    expect(ai).toContain('SOCIAL_AI_DRAFT_PORT_UNAVAILABLE');
    const task = read(postTask);
    expect(task).toContain('pub fn native_r3_post_task_router(');
    expect(task).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}/task-source"');
    expect(task).toContain('"/api/v1/holdings/{holding_slug}/posts/{post_id}/task"');
    expect(task).toContain('BETA_TASK_CREATOR_UNAVAILABLE');
    const pub = read('modules/collaboration/server/src/public/mod.rs');
    expect(pub).toContain('pub mod native_r3_post_ai_drafts;');
    expect(pub).toContain('pub mod native_r3_post_task;');
  });

  it('binds the cross-owner ports and admits the family at the gateway', () => {
    const gate = read(gateway);
    expect(gate).toContain('social_router(social_targets)');
    // Either the mounted beta router or the standalone per-route
    // routers must carry the family, with both ports bound.
    const mounted =
      gate.includes('beta_router(beta_targets)') ||
      (gate.includes('post_ai_drafts_router(') && gate.includes('native_r3_post_task_router('));
    expect(mounted).toBe(true);
    const aiBound = gate.includes('with_ai_port(') || gate.includes('.ai_port(');
    const taskBound = gate.includes('with_task_creator(') || gate.includes('with_beta_creator(');
    expect(aiBound).toBe(true);
    expect(taskBound).toBe(true);
    for (const pattern of [
      '"posts", _]',
      '"posts", _, "task-source"',
      '"posts", _, "task"',
      '"posts", _, "ai-drafts"',
    ]) {
      expect(gate, pattern).toContain(pattern);
    }
    const paths = JSON.parse(read('scripts/local/native-api-paths.json')) as {
      holdingPaths: { method: string; path: string }[];
    };
    for (const entry of [
      { method: 'GET', path: 'posts/{id}' },
      { method: 'POST', path: 'posts/{id}' },
      { method: 'POST', path: 'posts/{id}/ai-drafts' },
      { method: 'POST', path: 'posts/{id}/task' },
      { method: 'GET', path: 'posts/{id}/task-source' },
    ]) {
      expect(paths.holdingPaths).toContainEqual(entry);
    }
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
});
