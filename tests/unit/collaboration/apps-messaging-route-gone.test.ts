import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const root = resolve(__dirname, '../../..');
const read = (path: string) => readFileSync(resolve(root, path), 'utf8');
const suffix = 'api/v1/holdings/[holdingSlug]/messaging/[[...path]]/route.ts';
const apps = [
  'admin', 'assets', 'finance', 'launcher', 'learn', 'legal',
  'manufacturing', 'people', 'pms', 'pos', 'projects', 'recruit',
  'sales', 'service', 'supply', 'support',
] as const;
const handler = 'modules/collaboration/server/src/adapters/messaging_http.rs';
const gateway = 'platform/composition/src/private_development_api.rs';

describe('messaging route is retired to native transport', () => {
  it('has no app re-export for messaging in any app', () => {
    expect(apps).toHaveLength(16);
    for (const app of apps) {
      const file = `apps/${app}/src/app/${suffix}`;
      expect(existsSync(resolve(root, file)), file).toBe(false);
    }
  });

  it('serves the retired branches from the exact native messaging router', () => {
    const http = read(handler);
    expect(http).toContain('pub fn messaging_router');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/messaging/people"');
    expect(http).toContain('get(read_people)');
    expect(http).toContain('post(create_room)');
    expect(http).toContain('get(read_history).post(send_message)');
    expect(http).toContain('post(mark_read)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/messaging/files/{file_id}/discard"');
    expect(http).toContain('post(discard_file)');
    expect(http).toContain('get(read_channels).post(create_channel)');
    expect(http).toContain('pub async fn read_people(');
    expect(http).toContain('pub async fn mark_read(');
    expect(http).toContain('pub async fn discard_file(');
  });

  it('retains the messaging-files upload chain for named test callers, not production', () => {
    // Zero production callers; remaining callers are tests:
    // tests/unit/collaboration/collaboration-services.test.ts,
    // tests/integration/collaboration/messaging.test.ts, and
    // tests/integration/shared.attachments/attachment-formats.test.ts
    // (outside this lane). Deletion needs those migrated plus the
    // package.json exports / ownership entries removed by the lead.
    // The discard sub-chain had zero callers anywhere and is deleted:
    // the browser UI posts straight to the native discard route, whose
    // owner normalizes the reason (messaging_file_discard domain).
    for (const file of [
      'modules/collaboration/server/src/adapters/messaging-files.ts',
      'modules/collaboration/server/src/application/messaging-files.ts',
      'modules/collaboration/server/src/domain/messaging-files.ts',
      'modules/collaboration/server/src/public/messaging-files.ts',
    ]) {
      expect(existsSync(resolve(root, file)), file).toBe(true);
    }
    const pkg = read('modules/collaboration/server/package.json');
    expect(pkg).toContain('"./public/messaging-files"');
    expect(pkg).toContain('"./application/messaging-files"');
    expect(pkg).toContain('"./domain/messaging-files"');
    const adapter = read('modules/collaboration/server/src/adapters/messaging-files.ts');
    expect(adapter).toContain('export async function uploadMessagingFile');
    expect(adapter).toContain('export function validMessagingSignature');
    expect(adapter).not.toContain('discardMessagingFile');
    expect(read('modules/collaboration/server/src/public/messaging-files.ts')).not.toContain(
      'discardMessagingFile',
    );
    expect(read('modules/collaboration/server/src/public/native-messaging-page.ts')).not.toContain(
      'nativeDiscardMessagingFile',
    );
    expect(read('modules/collaboration/server/src/domain/messaging_file_discard.rs')).toContain(
      'normalize_discard_reason',
    );
    // Native replacement is bound in composition (Files-owned upload port).
    expect(read(handler)).toContain('put(upload_file)');
    expect(read(handler)).toContain('post(discard_file)');
    expect(read(gateway)).toContain('PgMessagingFiles::new(');
  });

  it('retains organization-channels and pins the live node-channels caller', () => {
    // Zero production callers in collaboration; remaining callers are
    // scripts/seed/seed-acme-organization.ts and
    // tests/integration/organization/organization-channels.test.ts
    // (both outside this lane). Native statements own the same kinds.
    const adapter = read('modules/collaboration/server/src/adapters/organization-channels.ts');
    expect(adapter).toContain('export async function stageOrganizationChannels');
    const native = read('modules/collaboration/server/src/adapters/native-organization-channels.ts');
    expect(native).toContain("call('collaboration_org_team'");
    expect(native).toContain("call('collaboration_org_room'");
    expect(
      read('modules/collaboration/server/src/adapters/notification_statement.rs'),
    ).toContain('pub async fn collaboration_org_team_statement(');
    const pkg = read('modules/collaboration/server/package.json');
    expect(pkg).toContain('"./public/organization-channels"');
    // organization-node-channels is a different chain with a live production
    // caller in the organization owner; it must not be deleted with this one.
    expect(pkg).toContain('"./public/organization-node-channels"');
    expect(
      read('modules/organization/server/src/adapters/organization.ts'),
    ).toContain('stageOrganizationNodeChannels');
  });

  it('mounts the native backend and gates messaging for registered Holdings', () => {
    const gate = read(gateway);
    expect(gate).toContain('messaging_router(');
    expect(gate).toContain('messaging_targets');
    expect(gate).toContain('["", "api", "v1", "holdings", _, "messaging", ..]');
    expect(read('platform/composition/src/collaboration.rs')).toContain(
      'MessagingHttpBackend for MessagingBackend',
    );
  });
});
