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
    expect(http).toContain('`/pms/guest-account`');
    expect(http).toContain('`charge.import_pos`');
    expect(http).toContain('attachment-bearing variants');
    expect(http).toContain('the beta-area refusal (no Rust');
    expect(http).toContain('`refund.*`/`booking.save` effect');
  });
});
