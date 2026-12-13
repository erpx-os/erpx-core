import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const activityPath = resolve(root, 'adapters', 'social-activity.ts');
const planner = src('notification_statement.rs');
const metrics = src('executive-metric-projections.ts');
const evidence = src('executive-main-evidence-sources.ts');

const FRAGMENTS = [
  'social_activity_visible_posts',
  'social_activity_visible_comments',
  'social_activity_reply_arm',
  'social_activity_mention_arm',
  'social_activity_final',
] as const;

describe('Social activity fact union on the native planner', () => {
  it('all five owner fragments are registered and read-only', () => {
    for (const kind of FRAGMENTS) {
      expect(planner).toContain(`"${kind}" =>`);
      const line = planner.split('\n').find(l => l.includes(`"${kind}" =>`))!;
      expect(line.match(/SELECT /g) ?? []).toHaveLength(1);
    }
  });

  // Lane 247 retired socialActivityEvents (zero prod consumers; executive
  // callers compose the registered fragments in Rust-owned reads).
  it('adapter no longer composes the activity union in TS', () => {
    expect(existsSync(activityPath)).toBe(false);
    for (const kind of FRAGMENTS) expect(planner).toContain(`"${kind}" =>`);
  });

  it('executive callers await the owner-planned source', () => {
    expect(metrics).not.toContain('await socialActivityEvents(a)');
    expect(metrics).toContain('const scope = await socialPostScope(a);');
    expect(metrics).toContain("'executive_metric_collaboration_thread_activity_month'");
    expect(evidence.match(/await socialActivityEvents\(actor\)/g) ?? []).toHaveLength(0);
    expect(evidence.match(/const scope = await socialPostScope\(actor\);/g) ?? []).toHaveLength(2);
    for (const kind of ['social_activity_evidence_search_q0c0', 'social_activity_evidence_search_q1c0', 'social_activity_evidence_search_q0c1', 'social_activity_evidence_search_q1c1', 'social_activity_evidence_read']) expect(planner).toContain(`"${kind}"`);
    expect(evidence).toContain('const kind = `social_activity_evidence_search_q${input.query ? 1 : 0}c${cursor ? 1 : 0}`;');
    expect(evidence).toContain('nativeOwnerReadAll<SocialActivityEvent>(db, actor.companyId, kind, values, { runtimePredicate: scope.sql })');
    expect(evidence).toContain("nativeOwnerReadFirst<SocialActivityEvent>(db, actor.companyId, 'social_activity_evidence_read', [...scope.bindings, recordId, Date.parse(filters.from), Date.parse(filters.to) + 86400000], undefined, { runtimePredicate: scope.sql })");
  });
});

describe('retirement:ts-statements', () => {
  it('drops 297 -> 292 with the activity union retired', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBe(19);
    expect(total).toBeLessThan(297);
  });
});
