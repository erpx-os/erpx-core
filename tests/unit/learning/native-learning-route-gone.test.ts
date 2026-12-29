import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

/**
 * Learning root route-retirement pin (L02).
 *
 * Bare GET|POST /api/v1/holdings/{holdingSlug}/learning is served by the
 * mounted Rust learning router (read_exact/command_exact) behind existing
 * gateway pins. The TS Next handler and the TS POST command bridge
 * (native-learning-command.ts) must stay deleted: purchase admission and
 * projection are fused in Rust (require_purchases on reads,
 * require_learning_purchase on all five commands), and attachment-bearing
 * completion still fails closed with LEARNING_ATTACHMENTS_UNAVAILABLE
 * exactly like the deleted bridge. Workplace page helpers stay as thin
 * forwards for RSC screens and are pinned below by their stale-name
 * absence, not by deletion.
 */
const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');

const ROUTE =
  'products/learn/ui/src/routes/api/v1/holdings/[holdingSlug]/learning/route.ts';
const COMMAND_BRIDGE = 'products/learn/ui/src/lib/native-learning-command.ts';
const HTTP = 'modules/learning/server/src/adapters/learning_http.rs';
const APPLICATION = 'modules/learning/server/src/application/learning.rs';
const PURCHASE_CONTROLS = 'modules/learning/server/src/domain/purchase_controls.rs';
const DOMAIN = 'modules/learning/server/src/domain/learning.rs';
const ADAPTERS = 'modules/learning/server/src/adapters/learning.rs';
const COMPOSITION = 'platform/composition/src/private_development_api.rs';
const GATEWAY_PATHS = 'scripts/local/native-api-paths.json';
const WORKPLACE = 'platform/workplace/src/lib/native-learning.ts';
const LEARN_PACKAGE = 'products/learn/ui/package.json';

describe('learning root TS handler stays deleted', () => {
  it('has no Next route file or POST command bridge on disk', () => {
    expect(existsSync(resolve(root, ROUTE)), ROUTE).toBe(false);
    expect(existsSync(resolve(root, COMMAND_BRIDGE)), COMMAND_BRIDGE).toBe(false);
  });

  it('exports neither the route nor the bridge from the learn UI package', () => {
    const pkg = JSON.parse(read(LEARN_PACKAGE)) as { exports: Record<string, string> };
    expect(pkg.exports).not.toHaveProperty(
      './routes/api/v1/holdings/[holdingSlug]/learning/route',
    );
    expect(pkg.exports).not.toHaveProperty('./lib/native-learning-command');
  });

  it('keeps no TS purchase preflight or shadow projection in the workplace helper', () => {
    const workplace = read(WORKPLACE);
    for (const stale of [
      'purchasePreflight',
      'nativeLearningProjectWorkspace',
      'nativeLearningProjectDetail',
      'learningPurchaseControls',
      'holdingResources',
    ]) {
      expect(workplace).not.toContain(stale);
    }
  });
});

describe('learning gateway pins route the bare root to Rust', () => {
  it('pins GET+POST learning plus workspace/detail/command subpaths', () => {
    const config = JSON.parse(read(GATEWAY_PATHS)) as {
      holdingPaths: Array<{ method: string; path: string }>;
    };
    const pins = config.holdingPaths.filter((entry) => entry.path.startsWith('learning'));
    expect(pins).toEqual(
      expect.arrayContaining([
        { method: 'GET', path: 'learning' },
        { method: 'POST', path: 'learning' },
        { method: 'GET', path: 'learning/workspace' },
        { method: 'GET', path: 'learning/assignments/{assignment_id}' },
        { method: 'POST', path: 'learning/assignments' },
        { method: 'POST', path: 'learning/courses' },
        { method: 'POST', path: 'learning/certificates/{certificate_id}/revoke' },
      ]),
    );
  });
});

describe('learning native surface owns the bare root', () => {
  it('serves GET read_exact and POST command_exact on the bare path', () => {
    const http = read(HTTP);
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/learning"');
    expect(http).toContain('get(read_exact).post(command_exact)');
  });

  it('fails closed on attachment-bearing completion like the deleted bridge', () => {
    const http = read(HTTP);
    expect(http).toContain('attachmentSetIds');
    expect(http).toContain('"LEARNING_ATTACHMENTS_UNAVAILABLE"');
    expect(http).toContain('Native Learning completion does not yet bind private attachments.');
  });

  it('fuses purchase admission into reads and all five commands', () => {
    const application = read(APPLICATION);
    expect(application).toContain('fn require_purchases');
    expect(application).toContain('require_learning_purchase(');
    for (const capability of [
      '"learn.courses"',
      '"learn.assignments"',
      '"learn.results"',
      '"learn.certificates"',
      '"people.learner-reference"',
    ]) {
      expect(application).toContain(capability);
    }
    expect(read(PURCHASE_CONTROLS)).toContain('"LEARNING_PURCHASE_REQUIRED"');
    expect(read(DOMAIN)).toContain('"PACKAGE_REQUIRED"');
    const purchasesOverrides = read(ADAPTERS)
      .split('fn purchases')
      .length - 1;
    expect(purchasesOverrides).toBeGreaterThanOrEqual(2);
  });

  it('is mounted in composition when learning targets are configured', () => {
    expect(read(COMPOSITION)).toContain('learning_http_router(learning_targets)');
  });
});

describe('learning course-catalog TS write client stays deleted (ret2620833)', () => {
  const NATIVE = 'modules/learning/server/src/public/native-learning.ts';

  it('keeps no createCourse/changeCourse TS execution in the native client', () => {
    const native = read(NATIVE);
    expect(native).not.toContain('createCourse');
    expect(native).not.toContain('changeCourse');
    expect(native).not.toContain('courseChangeStatuses');
  });

  it('keeps course create/read/change on the mounted Rust router', () => {
    const http = read(HTTP);
    expect(http).toContain('post(create_course)');
    expect(http).toContain('get(read_course).post(change_course)');
  });
});
