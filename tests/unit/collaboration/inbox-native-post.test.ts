import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, f), 'utf8');
const domain = src('domain/inbox_write.rs');
const application = src('application/inbox_write.rs');
const pg = src('adapters/inbox_write.rs');
const http = src('adapters/inbox_post_http.rs');
const planner = src('adapters/notification_statement.rs');
const retainedApp = src('application/inbox.ts');
const retainedDomain = src('domain/inbox.ts');
const retainedRoute = readFileSync(
  resolve(process.cwd(), 'products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/inbox/[[...path]]/route.ts'),
  'utf8',
);

describe('native inbox POSTs (W11)', () => {
  it('mounts both retained POST routes with origin and key guards', () => {
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/inbox/notices"');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/inbox/notifications/{notification_id}/state"');
    expect(retainedRoute).toContain('path[0]==="notices"');
    // TS state arm deleted (N507): gateway pin owns POST notifications/{id}/state.
    expect(retainedRoute).not.toContain('changeInboxState');
    // Absent Origin passes; a present one must equal the target origin.
    expect(http).toContain('Some(value) if value == target.origin => Ok(())');
    expect(http).toContain('"ORIGIN_FORBIDDEN",\n            "Use the application origin."');
    expect(http).toContain('"IDEMPOTENCY_KEY_REQUIRED",\n                "Idempotency-Key is required."');
    expect(retainedRoute).toContain('throw new ApiError(422,"IDEMPOTENCY_KEY_REQUIRED","Idempotency-Key is required.")');
    // Success stays in the retained {data} envelope.
    expect(http).toContain('bounded(receipt)');
  });

  it('mirrors the noticeInput zod bounds and the exactly-one refine', () => {
    expect(retainedDomain).toContain('title: z.string().trim().min(1).max(160)');
    expect(retainedDomain).toContain('body: z.string().trim().min(1).max(5000)');
    expect(retainedDomain).toContain('.max(100).default([])');
    expect(domain).toContain('utf16_len(text) <= 160');
    expect(domain).toContain('utf16_len(text) <= 5000');
    expect(domain).toContain('if list.len() > 100');
    expect(domain).toContain('Choose named recipients or one broadcast audience.');
    expect(retainedDomain).toContain('"Choose named recipients or one broadcast audience."');
    expect(domain).toContain('parse_notice_input');
  });

  it('mirrors the state-body guard (422 INVALID_INBOX_STATE) in native domain', () => {
    expect(domain).toContain('"INVALID_INBOX_STATE",\n        "Choose a read or archive state."');
    expect(domain).toContain('pub fn parse_state_input');
    expect(domain).toContain('value.as_bool().ok_or_else(invalid_state)?');
  });

  it('keeps send sequencing: replay, broadcast, rate limit, audience, active, writes, commit', () => {
    expect(retainedApp).toContain('const id = `notice-${key}`, operation = "inbox.notice.send";');
    expect(application).toContain('pub const NOTICE_SEND_OPERATION: &str = "inbox.notice.send";');
    expect(application).toContain('format!("notice-{key}")');
    expect(application).toContain('"BROADCAST_FORBIDDEN"');
    expect(application).toContain('"BROADCAST_SCOPE"');
    expect(application).toContain('"NOTICE_RATE_LIMIT"');
    expect(application).toContain('recent >= 20');
    expect(application).toContain('now - 3_600_000');
    expect(retainedApp).toContain('now - 3600000');
    expect(application).toContain('"AUDIENCE_TOO_LARGE"');
    expect(application).toContain('resolved.len() > 10_000');
    expect(application).toContain('"NO_RECIPIENTS"');
    expect(application).toContain('"RECIPIENT_UNAVAILABLE"');
    expect(retainedApp).toContain('"RECIPIENT_UNAVAILABLE", "Choose active accounts in this Company."');
    // Preview joins title and body with an em dash.
    expect(application).toContain('notice_preview(&input.title, &input.body)');
    expect(domain).toContain('format!("{title} \\u{2014} {body}")');
    expect(retainedApp).toContain('preview: `${input.title} — ${input.body}`');
    // HTTP layer maps the retained 429 for the rate-limit code.
    expect(http).toContain('error.code == "NOTICE_RATE_LIMIT"');
    expect(http).toContain('StatusCode::TOO_MANY_REQUESTS');
  });

  it('keeps change-state sequencing: native-owned branch, visibility, projection, legacy tail', () => {
    expect(application).toContain('delivery_native_owned');
    expect(application).toContain('change_field_state');
        expect(domain).toContain('"INBOX_ITEM_NOT_FOUND",\n        "This update is unavailable."');
    expect(retainedApp).toContain('"INBOX_ITEM_NOT_FOUND", "This update is unavailable."');
    expect(domain).toContain('"NATIVE_FIELD_INBOX_REQUIRED"');
    expect(retainedApp).toContain("'NATIVE_FIELD_INBOX_REQUIRED'");
    expect(application).toContain('candidate.event_id.starts_with("legacy:")');
    expect(retainedApp).toContain('row.event_id.startsWith("legacy:")');
    expect(domain).toContain('pub fn project_timestamps');
    expect(domain).toContain('Some(true) => Some(current_read_at.unwrap_or(now))');
    expect(retainedApp).toContain('state.read ? (row.read_at ?? ports.clock.now()) : null');
    // Calendar branch keeps appointment + recipient visibility.
    expect(application).toContain('calendar_appointment_exists');
    expect(application).toContain('calendar_recipient_exists');
    expect(application).toContain('staff_visible');
  });

  it('keeps the owner write SQL byte for byte against the planner', () => {
    const sql = [
      'INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES($1,$2,$3,\'notice\',$4,1,$5,\'notice\',$6,$7) ON CONFLICT(company_id,event_key) DO NOTHING',
      'INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES($1,$2,$3,$4,$5) ON CONFLICT(event_id,user_id) DO NOTHING',
      'UPDATE inbox_deliveries SET read_at=$1,archived_at=$2 WHERE id=$3 AND company_id=$4 AND user_id=$5',
      'UPDATE staff_notifications SET read_at=$1 WHERE id=$2 AND company_id=$3 AND user_id=$4',
      'INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) VALUES($1,$2,$3,$4,$5,$6::jsonb,$7,$8)',
      'INSERT INTO inbox_notice_targets(notice_id,company_id,user_id) VALUES($1,$2,$3)',
      'SELECT count(*)::int8 FROM inbox_notices WHERE company_id=$1 AND sender_user_id=$2 AND created_at>$3',
      'SELECT id FROM inbox_events WHERE company_id=$1 AND event_key=$2',
      'SELECT id FROM inbox_notices WHERE id=$1 AND company_id=$2',
    ];
    for (const statement of sql) expect(pg).toContain(statement);
    // Planner keeps the `?` forms of the same literals.
    expect(planner).toContain('"inbox_event_insert" => "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,actor_user_id,category,preview,created_at) VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT(company_id,event_key) DO NOTHING"');
    expect(planner).toContain('"inbox_delivery_state" => "UPDATE inbox_deliveries SET read_at=?,archived_at=? WHERE id=? AND company_id=? AND user_id=?"');
    expect(planner).toContain('"inbox_notice_insert" => "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at) VALUES(?,?,?,?,?,?::jsonb,?,?)"');
    expect(planner).toContain('"inbox_recent_notice_count" => "SELECT count(*)::int n FROM inbox_notices WHERE company_id=? AND sender_user_id=? AND created_at>?"');
  });

  it('fails audience delegates closed when composition supplies none', () => {
    expect(pg).toContain('INBOX_AUDIENCE_PORT_UNAVAILABLE');
    expect(pg).toContain('UnavailableInboxAudience');
    expect(pg).toContain('without_audience');
  });
});
