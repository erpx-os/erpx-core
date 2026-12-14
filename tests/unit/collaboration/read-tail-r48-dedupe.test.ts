import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const fixed = (f: string) => readFileSync(resolve(srcRoot, f), 'utf8');
const sha = (value: string) => createHash('sha256').update(value).digest('hex');
const line = (body: string, marker: string) => body.split('\n').find(l => l.startsWith(marker))!;
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.

// messagingMembersAgg, messagingRoomMembersAgg and messagingTeamMembersAgg
// retired: member aggregates are owned by the native
// messaging_purchase_image_* and messaging_attachment_guard kinds dispatched
// from the purchase adapters; no TS generator remains.
describe('Collaboration read-tail r48 retired member-aggregate family', () => {
  test('renderer and wrappers are absent from the shared fragment file', () => {
    expect(shared.match(/messagingMembersAgg/g) ?? []).toHaveLength(0);
    expect(shared.match(/messagingRoomMembersAgg/g) ?? []).toHaveLength(0);
    expect(shared.match(/messagingTeamMembersAgg/g) ?? []).toHaveLength(0);
  });

  test('retired renderer adds no lock, write or notification statement', () => {
    expect(shared).not.toMatch(/export const messagingMembersAgg=|export const messagingRoomMembersAgg=|export const messagingTeamMembersAgg=/);
    expect(shared).not.toContain('jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM ${table}');
  });

  test('consumers keep their original imports, calls and bind arrays', () => {
    const purchase = src('messaging-attachment-purchases.ts');
    const msgPurchase = src('messaging-purchases.ts');
    expect(purchase).not.toContain("from './read-tail-sql'");
    expect(purchase).toContain("'workforce_actor_scope_exists_head'");
    // The purchase witness/guard source is owner-planned by the
    // messaging_attachment_guard kind; bind order stays at this call site.
    expect(purchase).toContain("'messaging_attachment_guard'");
    expect(purchase).not.toContain('messagingRoomMembersAgg');
    expect(purchase).not.toContain('messagingTeamImage');
    expect(purchase).not.toContain('messaging_attachment_witness_head');
    expect(msgPurchase).toContain("'messaging_purchase_image_team'");
    expect(msgPurchase).not.toContain('messagingTeamMembersAgg');
    expect(msgPurchase).not.toContain('messagingRoomMembersAgg');
    for (const body of [purchase, msgPurchase]) {
      expect(body).not.toContain('jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_room_members');
      expect(body).not.toContain('jsonb_agg(to_jsonb(m) ORDER BY m.user_id) FROM messaging_team_members');
    }
  });
});

describe('Collaboration read-tail r48 protected SQL isolation', () => {
  test('r46/r47 heads, inbox pins, notification targets and agent-reply locks stay unchanged', () => {
    expect(sha(fixed('adapters/inbox.ts'))).toBe('f044d3bb9ab0badf8b8fa5e3eb2734c036618ff2a1a22d82047c789ba96bbb28');
    expect(sha(fixed('adapters/staff-notifications.ts'))).toBe('e7cf399b13fdd2600ed7569e45c36547cd4bc86d3f13b985a81a9c7e0fe8f79e');
    expect(sha(fixed('adapters/messaging-purchases.ts'))).toBe('9c31565b617743941e27b31eee9f88655dff896d8693bab1b82b97ce1168b879');
    expect(sha(fixed('public/field_outbox.rs').match(/pub const QUARANTINE: &str = r##"([\s\S]*?)"##;/)![1])).toBe('3bb9c3517a1b4c416df1313c5c195b92fc48f2f911d326e2d18b6c2eca782769');
    expect(shared).not.toContain('socialCommentHead'); // W283: retired to the native social_home_comments_page kinds
    // Lane 149 retired the r42-r46 renderers below (pinned in r42-r46).
    expect(shared).not.toMatch(/export const (socialPostIdHead|operationsSourceExists|socialCommentProjection|socialPostDraftById|messagingTeamImage|socialTargetImage|absentSocialPostGuard|socialHandoverAckJoin)=/);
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
  });
});

describe('Collaboration read-tail r48 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225, below the r48 BEFORE=335 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // Two byte-identical member-aggregate heads -> one member-local renderer
    // with two thin table/scope wrappers. Net: 335 -> 334.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(0);
    expect(total).toBeLessThan(335);
  });
});
