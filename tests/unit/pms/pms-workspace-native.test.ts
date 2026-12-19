import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const fromHere = (relative: string) => fileURLToPath(new URL(relative, import.meta.url));
const read = (relative: string) => readFileSync(fromHere(relative), 'utf8');

describe('native bare PMS workspace handler (owner-local)', () => {
  it('registers the exact-path GET/POST workspace routes beside the native subpaths', () => {
    const http = read('../../../modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms"');
    expect(http).toContain('get(read_workspace).post(workspace_command)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/rooms", get(read_rooms)');
    expect(http).toContain('"/api/v1/holdings/{holding_slug}/pms/front-desk"');
  });

  it('fails closed until composition opts in, for both read and command', () => {
    const http = read('../../../modules/pms/server/src/adapters/pms_http.rs');
    expect(http).toContain('"PMS_WORKSPACE_UNAVAILABLE"');
    expect(http).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
    expect(http).toContain('"PMS_WORKSPACE_REQUEST_INVALID"');
    expect(http).toContain('"PMS_WORKSPACE_COMMAND_INVALID"');
  });

  it('refuses rooms/housekeeping/front-desk list views so the native subpaths keep ownership', () => {
    const domain = read('../../../modules/pms/server/src/domain/pms_workspace.rs');
    expect(domain).toContain('is_native_elsewhere');
    expect(domain).toContain('"rooms" | "housekeeping" | "front-desk"');
    for (const section of ['reservations', 'guest-accounts', 'cashier', 'inventory', 'guests', 'night-audit']) {
      expect(domain).toContain(`"${section}"`);
    }
  });

  it('keeps POST blockers lead-owned: guest-account, charge.import_pos, attachments, dept/beta, refund/booking effects', () => {
    const http = read('../../../modules/pms/server/src/adapters/pms_http.rs');
    const registry = read('../../../modules/pms/server/src/domain/pms_workspace_command.rs');
    const retained = read('../../../modules/pms/server/src/application/pms.ts');
    const backend = read('../../../platform/composition/src/pms.rs');
    expect(http).toContain('`/pms/guest-account`');
    expect(http).toContain('`charge.import_pos`');
    expect(http).toContain('Attachment-bearing variants beyond the');
    expect(http).toContain('guest-account rejection and the beta-area refusal stay rejected');
    expect(http).toContain('exact_workspace_command_rejection(&operation)');
    expect(http).toContain('Restaurant charges must come from a POS transaction');
    expect(registry).toContain('"charge.import_pos"');
    expect(registry).toContain('D::ExactRejection("PMS_INTERNAL_COMMAND")');
    expect(registry).toContain('cmd("refund.request", L::Cashier, D::NotYetNative)');
    expect(registry).toContain('cmd("refund.approve", L::Cashier, D::NotYetNative)');
    expect(registry).toContain('cmd("booking.save", L::Generic, D::PropertyNative)');
    expect(retained).toContain('"PMS_ATTACHMENT_ACTION"');
    expect(retained).toContain('Files can be bound only to room-task completion, lost-property release, or OTA settlement.');
    expect(backend).toContain('if current.beta()');
    expect(backend).toContain('"PMS_BRANCH_REQUIRED"');
    expect(backend).toContain('"Select a company or branch area."');
    expect(backend).toContain('"PMS_WORKSPACE_COMMAND_UNAVAILABLE"');
  });
});
