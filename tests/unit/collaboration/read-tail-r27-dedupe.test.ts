import { readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, test } from 'vitest';

const srcRoot = resolve(__dirname, '../../../modules/collaboration/server/src');
const adapters = resolve(srcRoot, 'adapters');
const planner = readFileSync(resolve(adapters, 'notification_statement.rs'), 'utf8');
const purchases = readFileSync(resolve(adapters, 'work-social-purchases.ts'), 'utf8');

// AI-phase image projections that appeared at two read sites in
// work-social-purchases.ts: the raw `aiRows` and redacted `identity` readers.
// The raw read uses the native phase-image kind; the redacted identity read is
// now a closed native owner read with the same three binds and SQL bytes.
const RAW = "SELECT jsonb_build_object('draft',(SELECT to_jsonb(d) FROM social_ai_drafts d WHERE d.id=?),'usage',(SELECT to_jsonb(u) FROM social_ai_usage u WHERE u.id=?),'reply',(SELECT to_jsonb(r) FROM social_agent_replies r WHERE r.id=?))::text image";
const REDACTED = "SELECT jsonb_build_object('draft',(SELECT to_jsonb(d)-ARRAY['state','result_json'] FROM social_ai_drafts d WHERE d.id=?),'usage',(SELECT to_jsonb(u)-ARRAY['state','input_tokens','output_tokens','lease_until'] FROM social_ai_usage u WHERE u.id=?),'reply',(SELECT to_jsonb(r)-ARRAY['state','error','error_code','lease_until','updated_at'] FROM social_agent_replies r WHERE r.id=?))::text image";

describe('Collaboration read-tail r27 native AI-phase image family', () => {
  test('the owner planner keeps the redacted identity literal byte-identical', () => {
    expect(planner).toContain(`"work_social_ai_phase_identity" => "${REDACTED}"`);
    for (const sql of [RAW, REDACTED]) expect(sql.split('SELECT ').length - 1).toBe(4);
  });

  test('inline literals are gone and both live call sites use native reads', () => {
    expect(purchases).not.toContain("jsonb_build_object('draft'");
    expect(purchases).toContain("ownerRead(database,actor.companyId,'work_social_ai_phase_image',[phase.reservationId,phase.reservationId,phase.reply?.id??null])");
    expect(purchases).toContain("nativeOwnerReadFirst<string>(database,actor.companyId,'work_social_ai_phase_identity',[phase.reservationId,phase.reservationId,phase.reply?.id??null],'image')");
  });

  test('bind order at both former inline call sites is unchanged', () => {
    expect(purchases).toContain("'work_social_ai_phase_image',[phase.reservationId,phase.reservationId,phase.reply?.id??null]");
    expect(purchases).toContain("'work_social_ai_phase_identity',[phase.reservationId,phase.reservationId,phase.reply?.id??null]");
  });

  test('stays read-only and leaves LOCK TABLE / FOR UPDATE semantics untouched', () => {
    const lockRe = /INSERT INTO|DELETE FROM|UPDATE\s+\w+\s+SET|FOR\s+UPDATE|FOR\s+SHARE|LOCK\s+TABLE|pg_advisory/i;
    expect(RAW).not.toMatch(lockRe);
    expect(REDACTED).not.toMatch(lockRe);
    // the pre-existing lock statements in this file are byte-for-byte intact
    expect(purchases).not.toMatch(/LOCK TABLE|pg_advisory/);
    expect(purchases).toContain('nativeCollaborationLock(database,companyId,COLLABORATION_LOCK_WORK_SOCIAL_SOURCES)');
    expect(purchases).toContain("'work_social_unclaimable_pick'");
  });
});

describe('Collaboration read-tail r27 retirement check', () => {
  test('retirement:ts-statements stays strictly below the BEFORE=403 baseline', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const entry of readdirSync(dir, { withFileTypes: true })) {
        const path = resolve(dir, entry.name);
        if (entry.isDirectory()) walk(path);
        else if (entry.name.endsWith('.ts')) total += (readFileSync(path, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(srcRoot);
    // r27 deduped the AI-phase image projections; this family has since moved
    // to the native owner read registry with the same SQL bytes and binds.
    expect(total).toBeLessThanOrEqual(399);
    expect(total).toBeLessThan(403);
  });
});
