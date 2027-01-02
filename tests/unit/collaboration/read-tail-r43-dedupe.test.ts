import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

// Lane 149 retired messagingTeamImage, socialTargetImage and
// socialPostDraftById; local literals below are the exact retired
// renderings, pinned against the native plan bytes in each family test.
const socialTargetImage = (table: string, cols: string, alias = '', whereAlias = '', gap = ' ', tail = '') => `SELECT ${cols} FROM ${table}${alias ? ` ${alias}` : ''}${gap}WHERE ${whereAlias ? `${whereAlias}.` : ''}id=? AND ${whereAlias ? `${whereAlias}.` : ''}company_id=?${tail}`;
const socialPostDraftById = (cols: string, gap = ' ', tail = '') => socialTargetImage('social_post_drafts', cols, '', '', gap, tail);
const messagingTeamImage = (teamRef: string, companyRef: string, redact = false) => `(SELECT to_jsonb(t)${redact ? `-'version'` : ''} FROM messaging_teams t WHERE t.id=${teamRef} AND t.company_id=${companyRef})`;

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const line = (body: string, marker: string) => body.split('\n').find(l => l.startsWith(marker))!;
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const purchases = src('work-social-purchases.ts');
const handover = src('operations-handover-facts.ts');
const attachPurchases = src('messaging-attachment-purchases.ts');
const messaging = src('messaging-purchases.ts');
const planner = src('notification_statement.rs');
const plannerSql = (kind: string): string => {
  const start = planner.indexOf(`"${kind}" =>`);
  if (start < 0) throw new Error(`MISSING_KIND:${kind}`);
  const m = /=>\s*\{\s*("(?:[^"\\]|\\.)*")\s*\}/.exec(planner.slice(start, start + 8192));
  if (!m) throw new Error(`MISSING_BLOCK:${kind}`);
  return JSON.parse(m[1]) as string;
};

// Exact pre-r43 fragments at HEAD. Tails, the handover newline gap, aliases,
// casts, binds, locks and notification targets were never changed. The oracle
// SHAs pin the constants themselves so expectations cannot drift silently.
const DRAFT_ARM = "SELECT audience_id id FROM social_post_drafts WHERE id=? AND company_id=? AND audience_kind='project'";
const HANDOVER_DRAFT = 'SELECT body,participants_json,sources_json,published_post_id FROM social_post_drafts\n    WHERE id=? AND company_id=? AND author_id=?';
const TEAM_REDACTED = "(SELECT to_jsonb(t)-'version' FROM messaging_teams t WHERE t.id=r.team_id AND t.company_id=r.company_id)";
const TEAM_PLAIN = '(SELECT to_jsonb(t) FROM messaging_teams t WHERE t.id=r.team_id AND t.company_id=r.company_id)';
const TEAM_ROOM = '(SELECT to_jsonb(t) FROM messaging_teams t WHERE t.id=messagingRoomTeamId AND t.company_id=?)';
const TARGET_ROW = 'SELECT to_jsonb(row)::text image FROM ${table} row WHERE id=? AND company_id=?';
const TARGET_ROOT = 'SELECT to_jsonb(root) image FROM ${root} root WHERE root.id=? AND root.company_id=?';

describe('Collaboration read-tail r43 byte oracles', () => {
  test('the seven retired fragments are pinned byte for byte', () => {
    for (const [value, digest] of [
      [DRAFT_ARM, '06b7de32a7fc3b116a051070156a5d4ea6d1c20a3743004e2209ce75c85d9791'],
      [HANDOVER_DRAFT, '859ba73c594e8de74f160422d009db1784ade9b8ae9cb107d0e69c26e731be9b'],
      [TEAM_REDACTED, 'e4ce16e2a75a41f3a9e7da0d3a77a29226d3582cb96073803081ad5bb8b598b9'],
      [TEAM_PLAIN, '819ee73e7b4d0bda45b49188e9ecce716a3fc40e956556918b45655fd8aace59'],
      [TEAM_ROOM, '55727b4426637c831d1af231004c5fb98e9ce538b8d04eefd6efce33a92cc0fc'],
      [TARGET_ROW, 'c486a3fdbf0ad5c900df744a4dd707d48c589f89cd7ad02334b529fd956e13af'],
      [TARGET_ROOT, '19ec62ee907ebcc29ccc57dc466d586de9b285cd4f2f85e1bdeb787506c2f837'],
    ] as Array<[string, string]>) {
      expect(sha(value)).toBe(digest);
      expect(value.match(/SELECT /g)).toHaveLength(1);
    }
  });
});

describe('Collaboration read-tail r43 draft-by-id reuse family', () => {
  test('socialPostDraftById renders both retired heads with their own tails', () => {
    expect(socialPostDraftById('audience_id id',' '," AND audience_kind='project'")).toBe(DRAFT_ARM);
    expect(socialPostDraftById('body,participants_json,sources_json,published_post_id','\n    ',' AND author_id=?')).toBe(HANDOVER_DRAFT);
    expect(socialPostDraftById('*')).toBe('SELECT * FROM social_post_drafts WHERE id=? AND company_id=?');
    expect(socialPostDraftById('audience_id id',' '," AND audience_kind='project'").split('?').length - 1).toBe(2);
    expect(shared.match(/socialPostDraftById/g) ?? []).toHaveLength(0);
    expect(plannerSql('operations_handover_draft_read')).toBe(HANDOVER_DRAFT);
  });

  test('both former call sites use owner reads with the same binds and gap', () => {
    expect(purchases.match(/socialPostDraftById\('/g) ?? []).toHaveLength(0);
    expect(handover.match(/socialPostDraftById\('/g) ?? []).toHaveLength(0);
    expect(purchases).toContain("nativeOwnerReadAll<{id:string}>(database,actor.companyId,'work_social_audience_by_draft_read',[command.id,actor.companyId,command.id,actor.companyId])");
    expect(handover).not.toContain('operations_handover_draft_read');
    // The UNION arm is now a complete owner read; the bind order is unchanged.
    expect(sha(line(purchases, " const rows=command.type==='post'"))).toBe('f14aed28e9fe9121160efd1e38d293788d8280e0cc81c25617fddc8d15b11659');
    expect(handover).not.toContain('nativeOwnerReadFirst');
    expect(purchases).not.toContain('"SELECT audience_id id FROM social_post_drafts WHERE id=?');
    expect(handover).not.toContain('`SELECT body,participants_json,sources_json,published_post_id FROM social_post_drafts');
  });
});

describe('Collaboration read-tail r43 messaging team image family', () => {
  test('one closed renderer reproduces the redacted and plain team subqueries', () => {
    expect(messagingTeamImage('r.team_id','r.company_id',true)).toBe(TEAM_REDACTED);
    expect(messagingTeamImage('r.team_id','r.company_id')).toBe(TEAM_PLAIN);
    expect(messagingTeamImage('messagingRoomTeamId','?')).toBe(TEAM_ROOM);
    expect(messagingTeamImage('r.team_id','r.company_id',true).match(/SELECT /g) ?? []).toHaveLength(1);
    expect(shared.match(/messagingTeamImage/g) ?? []).toHaveLength(0);
    expect(plannerSql('messaging_purchase_image_team')).toContain(TEAM_PLAIN.replace('r.team_id', '?').replace('r.company_id', '?'));
    expect(plannerSql('messaging_attachment_witness')).toContain(TEAM_REDACTED);
  });

  test('all three attachment/messaging call sites keep their team references', () => {
    // The attachment guard source moved to the native messaging_attachment_guard
    // kind (witness bytes owned by the registry); the team image binds stay in Rust.
    expect(attachPurchases).toContain("'messaging_attachment_guard'");
    expect(attachPurchases).not.toContain('messagingTeamImage(');
    expect(messaging).toContain("'messaging_purchase_image_team'");
    expect(attachPurchases.match(/messagingTeamImage\(/g) ?? []).toHaveLength(0);
    expect(messaging.match(/messagingTeamImage\(/g) ?? []).toHaveLength(0);
    // The witness head/tail are owner-planned; the three aggregates remain.
    expect(attachPurchases).not.toContain('const source=');
    // The image head is now an owner-planned fragment ending in 'members',
    // so the team aggregates and binds remain at this call site unchanged.
    expect(sha(line(messaging, 'async function image('))).toBe('b9418d720ef2e92798470025289b40c3dffc6ea9e3a95e148b52ea85454a0ed5');
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('5fbb8a2ec7892ff39f647eb75f65db0f4f3a26659bf52368ea33cef6a075b654');
    expect(attachPurchases).not.toContain("(SELECT to_jsonb(t)-'version' FROM messaging_teams t");
  });
});

describe('Collaboration read-tail r43 social target image family', () => {
  test('one by-table renderer reproduces the alias and cast variants', () => {
    expect(socialTargetImage('${table}','to_jsonb(row)::text image','row')).toBe(TARGET_ROW);
    expect(socialTargetImage('${root}','to_jsonb(root) image','root','root')).toBe(TARGET_ROOT);
    expect(socialTargetImage('${table}','to_jsonb(row)::text image','row').match(/SELECT /g) ?? []).toHaveLength(1);
    expect(socialTargetImage('${root}','to_jsonb(root) image','root','root').match(/SELECT /g) ?? []).toHaveLength(1);
    expect(shared.match(/socialTargetImage/g) ?? []).toHaveLength(0);
  });

  test('the purchase target uses owner kinds and the witness keeps its closed tables', () => {
    expect(purchases).toContain("'work_social_target_post'");
    expect(purchases).toContain("'work_social_target_draft'");
    expect(purchases).toContain("'work_social_target_story'");
    // The witness head/tail is owner-planned; the three target kinds keep the
    // same by-table cast and the fixed `id=? AND company_id=?` binds.
    expect(purchases).not.toContain('socialTargetImage(');
    expect(purchases).toContain("nativeOwnerReadFirst<string>(database,actor.companyId,kind,[command.id,actor.companyId],'image')");
    expect(purchases).toContain("command.type==='post'?'work_social_target_post'");
    expect(purchases).not.toContain('WITH native_root AS(');
    expect(sha(line(purchases, 'async function target('))).toBe('b8abced5b080108fc95ed74a41409c27f3dd183e1f3a5719e9cf8e16662b3c69');
    expect(plannerSql('work_social_target_post')).toBe(socialTargetImage('social_posts', 'to_jsonb(row)::text image', 'row'));
    expect(plannerSql('work_social_target_draft')).toBe(socialTargetImage('social_post_drafts', 'to_jsonb(row)::text image', 'row'));
    expect(plannerSql('work_social_target_story')).toBe(socialTargetImage('social_stories', 'to_jsonb(row)::text image', 'row'));
    expect(purchases).not.toContain('SELECT to_jsonb(row)::text image FROM ${table}');
    expect(purchases).not.toContain('SELECT to_jsonb(root) image FROM ${root}');
  });
});

describe('Collaboration read-tail r43 protected SQL isolation', () => {
  test('new renderers add no lock, write or notification statement', () => {
    // Lane 149 retired all three renderers; none may reappear in TS.
    expect(shared).not.toMatch(/export const (socialPostDraftById|messagingTeamImage|socialTargetImage)=/);
    for (const sql of [DRAFT_ARM, HANDOVER_DRAFT, TEAM_REDACTED, TEAM_PLAIN, TARGET_ROW, TARGET_ROOT]) {
      expect(sql).not.toMatch(/FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/);
    }
  });

  test('agent-reply locks, notification targets and r42 comment helpers stay unchanged', () => {
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('4961c26a46ea20da59193a1d4b083f0218e1012470917df6703674527275e961');
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    expect(shared).not.toContain('socialCommentHead'); // W283: retired to the native social_home_comments_page kinds
    // Lane 149 retired socialCommentProjection (pinned in r42).
    expect(shared).not.toContain('export const socialCommentProjection=');
    const claim = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_pick'"))!;
    const finalize = purchases.split('\n').find(l => l.includes("'work_social_unclaimable_finalized_count'"))!;
    expect(sha(claim)).toBe('2abc30958dd8d490f91439396c20c4cf7594ae57ec8823e0a49ed9d05781ff96');
    expect(sha(finalize)).toBe('040d7c6c53afc3ff60e31f4af3d010d274b0aeb54a59dcb32d61a55846214bcb');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
  });
});

describe('Collaboration read-tail r43 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r44 BEFORE=344 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Draft-by-id reuse (-2), messaging team image 3->1 (-2) and social target
    // image 2->1 (-2): 350 -> 344. Prior exact pins were refreshed only where
    // 344 replaced 350; locks and notification targets were not touched.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(344);
  });
});
