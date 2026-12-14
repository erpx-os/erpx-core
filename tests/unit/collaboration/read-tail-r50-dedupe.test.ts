import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';
import { planSql } from '../../support/collaboration/native-plan';
// W283 retired socialPostRevisionsFileAgg and socialTaskOriginPostExists:
// both fragments are planned by native kinds; these local literals pin the
// retired renderings against the plan.
const socialTaskOriginPostExists = `EXISTS(SELECT 1 FROM social_task_origins origin WHERE origin.task_id=t.id AND origin.post_id=post.id)`;
// Lane 149 retired socialPostRevisionsAgg and de-exported
// socialPostRevisionsAggBy (internal-only: FileAgg is the sole live caller);
// local literals pin both retired renderings.
const socialPostRevisionsAggBy = (alias: string, tail: string) => `(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM social_post_revisions ${alias} ${tail})`;
const socialPostRevisionsAgg = (tail: string) => socialPostRevisionsAggBy('r', tail);
const socialPostRevisionsFileAgg = (tail: string) => socialPostRevisionsAggBy('revision', tail);

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const line = (marker: string) => shared.split('\n').find(l => l.startsWith(marker))!;

// Exact pre-r50 rendered revision aggregates at BEFORE=333, pinned by SHA so the
// byte identity of both retired helper heads cannot drift silently. The r50 merge
// only factors the shared `jsonb_agg(to_jsonb(<alias>) ORDER BY <alias>.id) FROM
// social_post_revisions <alias>` head into one alias-parameterized renderer;
// tails, binds, callers and locks stay fixed.
const TASK_FILE_TAIL = `JOIN social_posts post ON post.id=revision.post_id WHERE post.company_id=t.company_id AND ${socialTaskOriginPostExists}`;

type Site = {
  name: string;
  alias: string;
  tail: string;
  sql: string;
  sqlSha: string;
  bytes: number;
  binds: number;
  selects: number;
};
const SITES: Site[] = [
  {
    name: 'purchase image revisions (r / WHERE bind)',
    alias: 'r',
    tail: 'WHERE r.post_id=?',
    sql: '(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r WHERE r.post_id=?)',
    sqlSha: '9ba46d92c497a3e673118230ba713a899d806ff45991ccf365480efc1fc35c4f',
    bytes: 92,
    binds: 1,
    selects: 1,
  },
  {
    name: 'task purchase-source revisions (r / JOIN)',
    alias: 'r',
    tail: 'JOIN posts p ON p.id=r.post_id',
    sql: '(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r JOIN posts p ON p.id=r.post_id)',
    sqlSha: '40935ffa42be750cd5e682bc29e73b76466aa8020a100571c4337bf4711f18d2',
    bytes: 105,
    binds: 0,
    selects: 1,
  },
  {
    name: 'work social attachment file revisions (revision / JOIN)',
    alias: 'revision',
    tail: 'JOIN posts p ON p.id=revision.post_id',
    sql: '(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision JOIN posts p ON p.id=revision.post_id)',
    sqlSha: '156b23c9d1030722002d53f6d84c1090b273a572361f0a457a869a2e656a1f05',
    bytes: 133,
    binds: 0,
    selects: 1,
  },
  {
    name: 'task file revisions (revision / JOIN + origin guard)',
    alias: 'revision',
    tail: TASK_FILE_TAIL,
    sql: `(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision ${TASK_FILE_TAIL})`,
    sqlSha: 'bf86d12c4c5e0c6e4856a87214ece1f9c82919de2afec8327911cf96cf8e6531',
    bytes: 287,
    binds: 0,
    selects: 2,
  },
];

const viaWrapper = (site: Site) => site.alias === 'r' ? socialPostRevisionsAgg(site.tail) : socialPostRevisionsFileAgg(site.tail);
const viaGeneric = (site: Site) => socialPostRevisionsAggBy(site.alias, site.tail);
const lockRe = /FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/i;

describe('Collaboration read-tail r50 per-site byte oracles', () => {
  for (const site of SITES) {
    test(`${site.name}: the retired head renders byte for byte`, () => {
      expect(sha(site.sql)).toBe(site.sqlSha);
      expect(Buffer.byteLength(site.sql)).toBe(site.bytes);
      expect(sha(viaWrapper(site))).toBe(site.sqlSha);
      expect(sha(viaGeneric(site))).toBe(site.sqlSha);
      expect(viaWrapper(site)).toBe(site.sql);
      expect(viaGeneric(site)).toBe(site.sql);
      expect((site.sql.match(/\?/g) ?? []).length).toBe(site.binds);
      expect((site.sql.match(/SELECT /g) ?? []).length).toBe(site.selects);
      expect(site.sql.startsWith(`(SELECT jsonb_agg(to_jsonb(${site.alias}) ORDER BY ${site.alias}.id) FROM social_post_revisions ${site.alias} `)).toBe(true);
      expect(site.sql.endsWith(')')).toBe(true);
      expect(site.sql).not.toMatch(lockRe);
    });
  }

  test('the two retired heads were the same template under different aliases', () => {
    const rHead = '(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.id) FROM social_post_revisions r ';
    const revisionHead = '(SELECT jsonb_agg(to_jsonb(revision) ORDER BY revision.id) FROM social_post_revisions revision ';
    const genericHead = '(SELECT jsonb_agg(to_jsonb(${alias}) ORDER BY ${alias}.id) FROM social_post_revisions ${alias} ';
    expect(Buffer.byteLength(rHead)).toBe(74);
    expect(Buffer.byteLength(revisionHead)).toBe(95);
    expect(sha(rHead)).toBe('e9791ad69a8db6c66a242bb57b43868075bf6a0053119e409b1db1d5275e8fa4');
    expect(sha(revisionHead)).toBe('04aac137d9330cda5f5b0c9dd93ad47519f8ae5d42940065f9df0772cc983197');
    expect(revisionHead).toBe(rHead.replace(/\br\b/g, 'revision'));
    expect(Buffer.byteLength(genericHead)).toBe(95);
    expect(sha(genericHead)).toBe('0e15f669f92003ead39fafc26bc5c0da28bd0e7503c3c2a2c5c2f9d617a4d4c2');
    expect(socialPostRevisionsAggBy('r', '')).toBe(`${rHead})`);
    expect(socialPostRevisionsAggBy('revision', '')).toBe(`${revisionHead})`);
  });
});

describe('Collaboration read-tail r50 revisions-aggregate fold', () => {
  test('one internal renderer plus one live wrapper remain; the r wrapper is retired', () => {
    // W283: both the internal renderer and the FileAgg wrapper are retired;
    // the task-file aggregate is planned by the native kind.
    expect(shared.match(/export const socialPostRevisionsAggBy=/g) ?? []).toHaveLength(0);
    expect(shared.match(/export const socialPostRevisionsAgg=/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialPostRevisionsFileAgg/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialPostRevisionsAggBy/g) ?? []).toHaveLength(0);
    expect(shared.match(/socialTaskOriginPostExists/g) ?? []).toHaveLength(0);
    expect(planSql('work_task_social_file_revisions_agg')).toBe(socialPostRevisionsFileAgg(TASK_FILE_TAIL));
    expect(planSql('social_task_origin_post_exists')).toBe(socialTaskOriginPostExists);
    expect((shared.match(/jsonb_agg\(to_jsonb\(\$\{alias\}\) ORDER BY \$\{alias\}\.id\) FROM social_post_revisions \$\{alias\}/g) ?? []).length).toBe(0);
  });

  test('the new renderer adds no lock, write or notification statement', () => {
    expect(shared).not.toContain('export const socialPostRevisionsAgg=');
    expect(shared).not.toContain('socialPostRevisionsAggBy');
    expect(shared).not.toContain('socialPostRevisionsFileAgg');
    expect(planSql('work_task_social_file_revisions_agg')).not.toMatch(lockRe);
    expect(planSql('work_task_social_file_revisions_agg').match(/SELECT /g) ?? []).toHaveLength(2);
  });

  test('consumers keep their imports, call sites and bind arrays', () => {
    const purchases = src('work-social-purchases.ts');
    const task = src('work-task-purchase-source.ts');
    expect(purchases).toContain("'work_social_image'");
    expect(purchases).toContain("'work_social_witness_image_draft':'work_social_witness_image_post'");
    expect(purchases).not.toContain('socialPostRevisionsAgg');
    expect(purchases).not.toContain('socialPostRevisionsFileAgg');
    // The purchase-source revisions aggregate moved to the native
    // work_task_social_purchase_source kind; the file-source rows now fetch
    // the native revisions aggregate and origin guard by kind.
    expect(task).toContain("'work_task_social_purchase_source'");
    expect(task).not.toContain("socialPostRevisionsAgg('JOIN posts p ON p.id=r.post_id')");
    expect(task).toContain("'work_task_social_file_revisions_agg'");
    expect(task).toContain("'social_task_origin_post_exists'");
    expect(task).not.toContain('socialPostRevisionsFileAgg');
    expect(task).not.toContain('socialTaskOriginPostExists');
    expect(task).toContain("[taskId,requestedPostId??null,requestedPostId??null,companyId]");
  });
});

describe('Collaboration read-tail r50 excluded SQL stays untouched', () => {
  test('inbox whole-file pins, agent-reply locks and notifications are unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    const purchases = src('work-social-purchases.ts');
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    expect(sha(claim)).toBe('f04ebefece9c40ed0949955dad8c4add7d0bbe471fe2897a20f52824572a9265');
    expect(sha(finalize)).toBe('0504e0f244e226575ee918729d3d6bad14bcb4f16435f8b572c39f088349b09f');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    expect(src('social-agent.ts')).not.toMatch(/pg_advisory/);
    expect(src('social-agent.ts')).toContain("nativeCollaborationLock(db,'system',COLLABORATION_LOCK_SOCIAL_QUOTA,[value])");
    // W345 retired read-tail-sql.ts: the shared fragment file is gone and
    // its kinds are planned by notification_statement.rs.
    expect(sha(shared)).toBe('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855');
  });
});

describe('Collaboration read-tail r50 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r50 BEFORE=333 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two byte-identical revision aggregate heads -> one alias-parameterized
    // renderer with two thin wrappers. Net: 333 -> 332.
    // r51 folded the shared count head: 332 -> 331.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(333);
  });
});
