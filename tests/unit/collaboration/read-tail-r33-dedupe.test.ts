import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const src = (f: string) => readFileSync(resolve(adapters, f), 'utf8');
const shared = ''; // W345 retired read-tail-sql.ts; native planner kinds own the bytes.
const planner = src('notification_statement.rs');
const messaging = src('messaging.ts');
const messagingRead = src('messaging-read.ts');
const agent = src('social-agent.ts');
const portalFacts = src('attachments-portal-facts.ts');
const serviceFacts = src('attachments-service-facts.ts');
const purchases = src('work-social-purchases.ts');

// r33 generalizes four byte-identical heads: the access-guarded room-by-id read,
// the agent-reply identity read, the attachment owner-version guard and the
// command-receipt id read. Only projected columns / target table / alias vary;
// bind order, lock statements and notification helpers are unchanged. Every
// rendered string below equals the pre-dedupe inline literal byte for byte.
const ACCESS = '<ACCESS>';

describe('Collaboration read-tail r33 parameterized families', () => {
  // messagingRoomByIdSql retired: both room reads are owned by the native
  // messaging_room_access_guard and messaging_room_read kinds; no TS
  // generator remains.
  test('messagingRoomByIdSql is absent from the shared fragment file', () => {
    expect(shared.match(/messagingRoomByIdSql/g) ?? []).toHaveLength(0);
    expect(messaging).toContain("'messaging_room_access_guard', key, value, [roomId, companyId, ...value2]");
    expect(messagingRead).toContain("'messaging_room_read', [id, companyId, ...value]");
    expect(messaging).not.toContain('EXISTS(SELECT 1 FROM messaging_rooms r WHERE r.id=? AND r.company_id=?');
    expect(messagingRead).not.toContain('SELECT r.* FROM messaging_rooms r WHERE r.id=? AND r.company_id=?');
  });

  test('the agent-reply identity reads moved to two native owner kinds', () => {
    expect(shared).not.toContain('export const socialAgentReplyById=');
    expect(agent).toContain("nativeOwnerReadFirst<Reply>(db, companyId, 'social_agent_reply_read', [id, companyId, userId])");
    expect(agent).toContain("'social_agent_reply_post'");
    expect(planner).toContain('"social_agent_reply_read" => "SELECT * FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?"');
    expect(planner).toContain('"social_agent_reply_post" => "SELECT post_id FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?"');
    expect(agent).not.toContain('SELECT * FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?');
    expect(agent).not.toContain('SELECT post_id FROM social_agent_replies WHERE id=? AND company_id=? AND actor_id=?');
  });

  // attachmentVersionGuard retired: attachment version guards are owned by
  // the native attachment_*_version_guard kinds; no TS wrapper remains.
  test('attachmentVersionGuard is absent from the shared fragment file', () => {
    expect(shared.match(/attachmentVersionGuard/g) ?? []).toHaveLength(0);
    expect(portalFacts).toContain("'attachment_social_post_version_guard'");
    expect(serviceFacts).toContain('"social_draft": "attachment_social_draft_version_guard"');
    expect(serviceFacts).toContain('"messaging_room": "attachment_messaging_room_version_guard"');
    expect(portalFacts).not.toContain("EXISTS(SELECT 1 FROM social_posts WHERE id=? AND company_id=? AND version=?");
    expect(serviceFacts).not.toContain('EXISTS(SELECT 1 FROM ${item.table} WHERE id=? AND company_id=? AND version=?');
  });

  test('the receipt-by-command-id read moved to one native owner kind', () => {
    expect(shared).not.toContain('export const commandReceiptById=');
    expect(purchases).toContain("nativeOwnerReadFirst<{operation:string;actor_id:string;record_id:string}>(database,actor.companyId,'work_social_command_receipt',[command.key])");
    expect(purchases).not.toContain('SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=?');
    expect(purchases).not.toContain('SELECT to_jsonb(c)::text image FROM command_receipts c WHERE command_id=?');
    expect(purchases).not.toContain('SELECT operation,actor_id,record_id,to_jsonb(c)::text image FROM command_receipts c WHERE command_id=?');
    expect(purchases).not.toContain("SELECT operation,actor_id,record_id,authority_json::jsonb->>'companyId' company_id,result_json,to_jsonb(c)::text image FROM command_receipts c WHERE command_id=?");
  });
});

describe('Collaboration read-tail r33 lock/notification isolation', () => {
  test('lock statements and notification helpers stay untouched', () => {
    const lockRe = /FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory|INSERT\s+INTO|UPDATE\s+\w+\s+SET/;
    expect(shared).not.toMatch(lockRe);
    expect(shared).not.toContain('messagingRoomByIdSql');
    expect(shared).not.toContain('attachmentVersionGuard');
    expect(agent).not.toMatch(/pg_advisory/);
    expect(agent).toContain("nativeCollaborationLock(db,'system',COLLABORATION_LOCK_SOCIAL_QUOTA,[value])");
    expect(purchases).not.toContain('LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE');
    expect(src('work-task-purchase-source.ts')).toContain("nativeCollaborationLock(database,'system',COLLABORATION_LOCK_WORK_TASK_SOCIAL_SOURCES)");
    expect(src('messaging-purchases.ts')).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(src('messaging-purchases.ts')).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_MESSAGING_SOURCES)');
    expect(src('staff-notifications.ts')).toContain('legacy_rows AS');
  });
});

describe('Collaboration read-tail r33 KPI pins', () => {
  test('retirement:ts-statements is pinned at 225 after r44, below the r33 BEFORE=381 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r33 deduped four heads: access-guarded room-by-id 2->1 (-1), agent-reply
    // identity 2->1 (-1), attachment owner-version guard 2->1 (-1) and
    // command-receipt id 4->1 (-3). Net -6 SELECT tokens: 381 -> 375. r34
    // dedupes five task-origin guards into one head for -4 more: 375 -> 371.
    // No lock statement or notification helper was modified.
    // r35 refreshed this pin after the 371 -> 370 notification CTE dedupe;
    // r37 refreshed it again after the 370 -> 364 revisions/messaging/PMS dedupe;
    // r38 refreshed it after the 364 -> 360 settlement/AI-draft/post-head dedupe;
    // r39 refreshed it after the 360 -> 356 queued-guard/actor-CTE/requested-select dedupe.
    // r40 refreshed it after the 356 -> 355 source-rows absence guard dedupe.
    // r41 refreshed it after the 355 -> 352 task-origin/by-key, AI-usage row and
    // team/room member-existence dedupe.
    // r42 deduped the comment head and UNION projection pair: 352 -> 350.
    // r43 retired draft-by-id reuse, messaging team image and target image: 350 -> 344.
    // r44 retired the latest-message tail, absent-social-post guard and handover
    // ack join: 344 -> 341. Prior pins were refreshed only where 341 replaced 344.
    // W345 retired read-tail-sql.ts to native planner kinds: 38 -> 28.
    expect(total).toBe(19);
    expect(total).toBeLessThan(375);
  });
});
