import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(process.cwd(), 'modules/collaboration/server/src');
const src = (f: string) => readFileSync(resolve(root, 'adapters', f), 'utf8');
const planner = src('notification_statement.rs');
const lane16 = readFileSync(
  resolve(root, 'adapters', 'native_lane_16', 'postgres.rs'),
  'utf8',
);

const READS = {
  subscriptionTable: ['web_push_subscription_table', "SELECT to_regclass('push_subscriptions') AS name"],
  fanoutSubscriptions: ['web_push_fanout_subscriptions', 'SELECT s.*,p.* FROM push_subscriptions s JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id WHERE p.enabled=true ORDER BY s.scan_at,s.id LIMIT 25'],
  newDeliveries: ['web_push_new_deliveries', 'SELECT d.id,d.delivered_at,e.category FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id WHERE d.company_id=? AND d.user_id=? AND NOT erpx_field_push_source(e.source_type,e.source_id,e.company_id) AND (d.delivered_at,d.id)>(?,?) ORDER BY d.delivered_at,d.id LIMIT 50'],
  currentDelivery: ['web_push_current_delivery', 'SELECT j.*,s.user_id,s.session_id,s.origin,s.inbox_path,s.sealed_subscription,p.enabled,p.work_enabled,p.mention_enabled,p.system_enabled,p.calendar_enabled,p.notice_enabled,p.quiet_start_minute,p.quiet_end_minute,d.read_at,d.archived_at,e.category FROM push_delivery_jobs j JOIN push_subscriptions s ON s.id=j.subscription_id JOIN push_preferences p ON p.company_id=s.company_id AND p.user_id=s.user_id JOIN inbox_deliveries d ON d.id=j.inbox_delivery_id JOIN inbox_events e ON e.id=d.event_id WHERE j.id=? AND j.lease_token=?'],
} as const;

describe('Web-push read oracles on the native planner', () => {
  it('planner owns all four retired reads byte for byte', () => {
    for (const [kind, sql] of Object.values(READS)) {
      expect(planner).toContain(`"${kind}"`);
      expect(planner).toContain(sql);
      expect(sql.match(/SELECT /g) ?? []).toHaveLength(1);
    }
  });

  it('the TS adapter and lane-16 push bridge are deleted', () => {
    // Migrated from the retired adapter assertions: adapters/web-push.ts is
    // gone and the native-lane-16 TS client exports no push reads. Their
    // strict shapes are owned by the Rust lane-16 http/application tests.
    expect(existsSync(resolve(root, 'adapters', 'web-push.ts'))).toBe(false);
    const client = src('native-lane-16/client.ts');
    expect(client).not.toContain('pushPreferences');
    expect(client).not.toContain('pushSessionSubscriptionCount');
    expect(client).not.toContain('pushEndpointOwner');
    expect(client).toContain('taskSocialOrigin');
  });

  it('keeps the lane-16 native push reads in the Rust postgres constants', () => {
    expect(lane16).toContain('SQL_PUSH_PREFERENCES');
    expect(lane16).toContain('SELECT * FROM push_preferences WHERE company_id=? AND user_id=?');
    expect(lane16).toContain('SQL_PUSH_SESSION_COUNT');
    expect(lane16).toContain('SELECT count(*)::int n FROM push_subscriptions WHERE company_id=? AND user_id=? AND session_id=?');
    expect(lane16).toContain('SQL_PUSH_ENDPOINT_OWNER');
    expect(lane16).toContain('SELECT id,user_id,session_id FROM push_subscriptions WHERE company_id=? AND endpoint_hash=?');
  });
});

describe('retirement:ts-statements', () => {
  it('drops 306 -> 297 with the web-push and handover reads retired', () => {
    let total = 0;
    const walk = (dir: string) => {
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = resolve(dir, e.name);
        if (e.isDirectory()) walk(p);
        else if (e.name.endsWith('.ts')) total += (readFileSync(p, 'utf8').match(/SELECT /g) ?? []).length;
      }
    };
    walk(root);
    expect(total).toBe(0);
    expect(total).toBeLessThan(306);
  });
});
