import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';

const read = (rel: string) => readFile(new URL(`../../../${rel}`, import.meta.url), 'utf8');

describe('beta native handlers (W11)', () => {
  it('routes are exactly the retained TS beta paths, never feed/*', async () => {
    const http = await read('modules/manage-erpx/server/src/adapters/beta_http.rs');
    for (const route of [
      '"/api/v1/holdings/{holding_slug}/beta/home"',
      '"/api/v1/holdings/{holding_slug}/beta/meta"',
      '"/api/v1/holdings/{holding_slug}/beta/suggestions"',
      '"/api/v1/holdings/{holding_slug}/beta/agent-replies/{id}"',
    ]) {
      expect(http).toContain(route);
    }
    expect(http).not.toContain('/feed');
    expect(http).not.toContain('/beta/drafts');
    expect((http.match(/\.route\(/g) ?? []).length).toBe(4);
    // The TS allowlist this mirrors serves GET home/meta/suggestions and
    // POST agent-replies/{id} (drafts/uploads already native under feed/*).
    const allowlist = await read('platform/contracts/src/work-social-api.ts');
    expect(allowlist).toContain("['home','meta','suggestions']");
    expect(allowlist).toContain("path[0]==='agent-replies'");
    const tsApi = await read('modules/manage-erpx/server/src/application/api.ts');
    expect(tsApi).toContain('path[0] === "suggestions"');
    expect(tsApi).toContain('path[0] === "home"');
    expect(tsApi).toContain('path[0] === "meta"');
    expect(tsApi).toContain('path[0] === "agent-replies"');
  });

  it('query bounds and messages mirror the TS zod rules', async () => {
    const domain = await read('modules/manage-erpx/server/src/domain/beta_feed.rs');
    for (const fragment of [
      '"Number must be greater than or equal to 1"',
      '"Number must be less than or equal to 20"',
      '"Number must be greater than 0"',
      '"String must contain at most 160 character(s)"',
      '"String must contain at least 1 character(s)"',
      'matches!(trigger, "@" | "#")',
      'matches!(value, "conversations" | "milestones")',
      '(8..=120).contains(&key.len())',
      'pub const MAX_BODY: usize = 24_000;',
    ]) {
      expect(domain).toContain(fragment);
    }
    const tsApi = await read('modules/manage-erpx/server/src/application/api.ts');
    expect(tsApi).toContain('.min(1).max(20)');
    expect(tsApi).toContain('.int().positive()');
    expect(tsApi).toContain('z.enum(["@", "#"])');
    expect(tsApi).toContain('z.enum(["conversations", "milestones"])');
    expect(tsApi).toContain('/^[a-zA-Z0-9:_.-]{8,120}$/');
  });

  it('POST order is body (origin/size/JSON, 413) before the key rule', async () => {
    const http = await read('modules/manage-erpx/server/src/adapters/beta_http.rs');
    expect(http).toContain('StatusCode::PAYLOAD_TOO_LARGE');
    expect(http).toContain('"INPUT_TOO_LARGE"');
    expect(http).toContain('"INVALID_JSON", "Provide a JSON request."');
    expect(http).toContain('"Provide an Idempotency-Key."');
    expect(http).toContain('{"data": self.data}');
    const handler = http.slice(http.indexOf('async fn command_agent_reply'));
    expect(handler.indexOf('too_large()')).toBeGreaterThanOrEqual(0);
    expect(handler.indexOf('too_large()')).toBeLessThan(handler.indexOf('INVALID_JSON'));
    expect(handler.indexOf('INVALID_JSON')).toBeLessThan(handler.indexOf('command_key_required()'));
    const betaBody = await read('modules/manage-erpx/server/src/adapters/beta-http.ts');
    expect(betaBody).toContain('24000');
    expect(betaBody).toContain('INPUT_TOO_LARGE');
    expect(betaBody).toContain('INVALID_JSON');
  });

  it('meta assembly keys and people projection mirror TS', async () => {
    const domain = await read('modules/manage-erpx/server/src/domain/beta_feed.rs');
    for (const fragment of [
      '"handoffContext"',
      '"companyId"',
      '"assignmentId"',
      '"people": people',
      '"branches"',
      '"audiences"',
      '"projects"',
      '"drafts"',
      '"tasks"',
      '"branchId"',
    ]) {
      expect(domain).toContain(fragment);
    }
    const tsApi = await read('modules/manage-erpx/server/src/application/api.ts');
    for (const fragment of ['handoffContext', 'audiences', 'projects', 'drafts', 'tasks']) {
      expect(tsApi).toContain(fragment);
    }
    expect(tsApi).toContain('id: p.user_id');
    expect(tsApi).toContain('name: p.legal_name');
    expect(tsApi).toContain('branchId: p.branch_id');
  });
});
